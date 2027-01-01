use std::sync::OnceLock;

use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    digest::{digest, SHA256, SHA512},
    rand::SystemRandom,
    signature::{EcdsaKeyPair, Ed25519KeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};

pub const TOUCHED: u8 = 0x01;
pub const UNTOUCHED: u8 = 0x00;
const APPLICATION: &[u8] = b"ssh:";
const COUNTER: u32 = 7;
const ARMOR_COLUMNS: usize = 70;

enum Secret {
    Ed25519(Ed25519KeyPair),
    P256(EcdsaKeyPair),
}

pub struct Authenticator {
    secret: Secret,
}

fn string(value: &[u8]) -> Vec<u8> {
    [&(value.len() as u32).to_be_bytes(), value].concat()
}

fn mpint(scalar: &[u8]) -> Vec<u8> {
    let start = scalar.iter().position(|byte| *byte != 0).unwrap_or(0);
    let digits = &scalar[start..];
    let sign: &[u8] = if digits[0] & 0x80 == 0 { &[] } else { &[0] };
    string(&[sign, digits].concat())
}

impl Authenticator {
    pub fn ed25519() -> Self {
        let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).expect("ed25519 key");
        let pair = Ed25519KeyPair::from_pkcs8(document.as_ref()).expect("ed25519 key pair");
        Self {
            secret: Secret::Ed25519(pair),
        }
    }

    pub fn p256() -> Self {
        let random = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let document = EcdsaKeyPair::generate_pkcs8(algorithm, &random).expect("p256 key");
        let pair =
            EcdsaKeyPair::from_pkcs8(algorithm, document.as_ref(), &random).expect("p256 key pair");
        Self {
            secret: Secret::P256(pair),
        }
    }

    fn key_type(&self) -> &'static str {
        match self.secret {
            Secret::Ed25519(_) => "sk-ssh-ed25519@openssh.com",
            Secret::P256(_) => "sk-ecdsa-sha2-nistp256@openssh.com",
        }
    }

    fn key_blob(&self) -> Vec<u8> {
        let key_type = string(self.key_type().as_bytes());
        let point = match &self.secret {
            Secret::Ed25519(pair) => string(pair.public_key().as_ref()),
            Secret::P256(pair) => {
                [string(b"nistp256"), string(pair.public_key().as_ref())].concat()
            }
        };
        [key_type, point, string(APPLICATION)].concat()
    }

    pub fn public_key(&self) -> String {
        format!("{} {}", self.key_type(), STANDARD.encode(self.key_blob()))
    }

    fn raw_signature(&self, data: &[u8]) -> Vec<u8> {
        match &self.secret {
            Secret::Ed25519(pair) => pair.sign(data).as_ref().to_vec(),
            Secret::P256(pair) => {
                let fixed = pair
                    .sign(&SystemRandom::new(), data)
                    .expect("p256 signature");
                let (r, s) = fixed.as_ref().split_at(32);
                [mpint(r), mpint(s)].concat()
            }
        }
    }

    pub fn sign(&self, namespace: &str, message: &str, flags: u8) -> String {
        let header = [string(namespace.as_bytes()), string(b""), string(b"sha512")].concat();
        let hash = string(digest(&SHA512, message.as_bytes()).as_ref());
        let signed = [b"SSHSIG".as_slice(), &header, &hash].concat();
        let presence = [&[flags], COUNTER.to_be_bytes().as_slice()].concat();
        let data = [
            digest(&SHA256, APPLICATION).as_ref(),
            &presence,
            digest(&SHA256, &signed).as_ref(),
        ]
        .concat();
        let signature = [
            string(self.key_type().as_bytes()),
            string(&self.raw_signature(&data)),
            presence,
        ]
        .concat();
        let envelope = [
            b"SSHSIG".to_vec(),
            1u32.to_be_bytes().to_vec(),
            string(&self.key_blob()),
            header,
            string(&signature),
        ]
        .concat();
        armor(&STANDARD.encode(envelope))
    }
}

fn armor(encoded: &str) -> String {
    let lines = encoded
        .as_bytes()
        .chunks(ARMOR_COLUMNS)
        .map(|line| String::from_utf8_lossy(line).into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    format!("-----BEGIN SSH SIGNATURE-----\n{lines}\n-----END SSH SIGNATURE-----\n")
}

pub fn registered_approver() -> &'static Authenticator {
    static APPROVER: OnceLock<Authenticator> = OnceLock::new();
    APPROVER.get_or_init(Authenticator::ed25519)
}
