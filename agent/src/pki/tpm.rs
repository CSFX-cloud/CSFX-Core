use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

const PERSISTENT_HANDLE: &str = "0x81010010";
const DEVICE: &str = "/dev/tpmrm0";
const TCTI_ENV: &str = "TPM2TOOLS_TCTI";
const KEY_ALGORITHM: &str = "ecc256:ecdsa-sha256:null";
const KEY_ATTRIBUTES: &str =
    "fixedtpm|fixedparent|sensitivedataorigin|userwithauth|restricted|sign";
const QUOTE_PCRS: &str = "sha256:0,1,2,3,4,5,6,7";

static TPM: Mutex<()> = Mutex::new(());

pub struct Quote {
    pub attest: Vec<u8>,
    pub signature: Vec<u8>,
}

struct Scratch {
    directory: PathBuf,
}

impl Scratch {
    fn new() -> Result<Self> {
        let directory = std::env::temp_dir().join(format!("csfx-tpm-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).context("Failed to create TPM scratch directory")?;
        Ok(Self { directory })
    }

    fn path(&self, name: &str) -> String {
        self.directory.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.directory) {
            tracing::warn!(error = %error, "TPM scratch directory could not be removed");
        }
    }
}

pub fn available() -> bool {
    std::env::var_os(TCTI_ENV).is_some() || Path::new(DEVICE).exists()
}

fn exclusive() -> Result<MutexGuard<'static, ()>> {
    TPM.lock().map_err(|_| anyhow!("TPM lock poisoned"))
}

fn run(program: &str, args: &[&str]) -> Result<()> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("Failed to run {program}"))?;
    if !output.status.success() {
        bail!(
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn read(path: &str) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("Failed to read TPM output {path}"))
}

fn flush_transient_objects() -> Result<()> {
    run("tpm2_flushcontext", &["-t"])
}

fn create_key(scratch: &Scratch) -> Result<()> {
    let (primary, public, private, loaded) = (
        scratch.path("primary.ctx"),
        scratch.path("key.pub"),
        scratch.path("key.priv"),
        scratch.path("key.ctx"),
    );
    run(
        "tpm2_createprimary",
        &["-C", "o", "-g", "sha256", "-G", "ecc", "-c", &primary],
    )?;
    flush_transient_objects()?;
    run(
        "tpm2_create",
        &[
            "-C",
            &primary,
            "-G",
            KEY_ALGORITHM,
            "-a",
            KEY_ATTRIBUTES,
            "-u",
            &public,
            "-r",
            &private,
        ],
    )?;
    flush_transient_objects()?;
    run(
        "tpm2_load",
        &["-C", &primary, "-u", &public, "-r", &private, "-c", &loaded],
    )?;
    run(
        "tpm2_evictcontrol",
        &["-C", "o", "-c", &loaded, PERSISTENT_HANDLE],
    )
}

pub fn ensure_key() -> Result<()> {
    let _tpm = exclusive()?;
    if run("tpm2_readpublic", &["-c", PERSISTENT_HANDLE]).is_ok() {
        return Ok(());
    }
    let scratch = Scratch::new()?;
    flush_transient_objects()?;
    let created = create_key(&scratch);
    flush_transient_objects()?;
    created?;
    tracing::info!(handle = PERSISTENT_HANDLE, "TPM: agent key created");
    Ok(())
}

pub fn public_key_der() -> Result<Vec<u8>> {
    let _tpm = exclusive()?;
    let scratch = Scratch::new()?;
    let output = scratch.path("public.der");
    run(
        "tpm2_readpublic",
        &["-c", PERSISTENT_HANDLE, "-f", "der", "-o", &output],
    )?;
    read(&output)
}

pub fn sign(message: &[u8]) -> Result<Vec<u8>> {
    let _tpm = exclusive()?;
    let scratch = Scratch::new()?;
    let (input, digest, ticket, signature) = (
        scratch.path("message.bin"),
        scratch.path("digest.bin"),
        scratch.path("ticket.bin"),
        scratch.path("signature.der"),
    );
    std::fs::write(&input, message).context("Failed to stage TPM message")?;
    run(
        "tpm2_hash",
        &[
            "-C", "o", "-g", "sha256", "-o", &digest, "-t", &ticket, &input,
        ],
    )?;
    run(
        "tpm2_sign",
        &[
            "-c",
            PERSISTENT_HANDLE,
            "-g",
            "sha256",
            "-s",
            "ecdsa",
            "-d",
            "-t",
            &ticket,
            "-f",
            "plain",
            "-o",
            &signature,
            &digest,
        ],
    )?;
    read(&signature)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn quote(qualifying_data: &[u8]) -> Result<Quote> {
    let _tpm = exclusive()?;
    let scratch = Scratch::new()?;
    let (attest, signature) = (scratch.path("quote.msg"), scratch.path("quote.sig"));
    run(
        "tpm2_quote",
        &[
            "-c",
            PERSISTENT_HANDLE,
            "-l",
            QUOTE_PCRS,
            "-q",
            &hex(qualifying_data),
            "-g",
            "sha256",
            "-f",
            "plain",
            "-m",
            &attest,
            "-s",
            &signature,
        ],
    )?;
    Ok(Quote {
        attest: read(&attest)?,
        signature: read(&signature)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualifying_data_is_passed_as_lowercase_hex() {
        assert_eq!(hex(&[0x00, 0xab, 0x10]), "00ab10");
    }
}
