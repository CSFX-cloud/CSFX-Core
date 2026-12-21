use anyhow::{bail, Context, Result};
use csfx_agent_api::ceph::{CephNodePlan, OsdBacking, OsdPlan, DATA_MOUNT};
use std::path::{Path, PathBuf};
use tracing::{info, warn};

use super::conf::give_to_ceph;
use super::mon::local_ids;
use crate::cmd;
use crate::loop_image;
use crate::master_join::{systemctl, write_file};

const OSD_ROOT: &str = "/var/lib/ceph/osd";
const DONE_MARKER: &str = "done";
const IMAGE_MARKER: &str = "csfx-image";

fn osd_dir(id: u32) -> String {
    format!("{OSD_ROOT}/ceph-{id}")
}

fn osd_unit(id: u32) -> String {
    format!("csfx-ceph-osd@{id}.service")
}

fn image_path(id: u32) -> PathBuf {
    Path::new(DATA_MOUNT)
        .join("ceph")
        .join(format!("osd-{id}.img"))
}

pub async fn ensure_osd(osd: &OsdPlan) -> Result<()> {
    let dir = osd_dir(osd.id);
    if Path::new(&dir).join(DONE_MARKER).exists() {
        if let OsdBacking::File { size_bytes } = osd.backing {
            grow_image(osd.id, size_bytes).await?;
        }
    } else {
        create_osd(osd, &dir).await?;
    }
    systemctl("start", &osd_unit(osd.id)).await
}

async fn create_osd(osd: &OsdPlan, dir: &str) -> Result<()> {
    if Path::new(dir).exists() {
        std::fs::remove_dir_all(dir).with_context(|| format!("Failed to clear {dir}"))?;
    }
    std::fs::create_dir_all(dir).with_context(|| format!("Failed to create {dir}"))?;
    let device = match &osd.backing {
        OsdBacking::Device { path } => {
            ensure_blank_disk(path).await?;
            path.clone()
        }
        OsdBacking::File { size_bytes } => {
            let image = image_path(osd.id);
            loop_image::ensure_len(&image, *size_bytes).await?;
            write_file(
                &format!("{dir}/{IMAGE_MARKER}"),
                &image.to_string_lossy(),
                0o644,
            )?;
            loop_image::attach(&image).await?
        }
    };
    std::os::unix::fs::symlink(&device, format!("{dir}/block"))
        .with_context(|| format!("Failed to link {device} into {dir}"))?;
    write_file(&format!("{dir}/type"), "bluestore\n", 0o644)?;
    write_file(
        &format!("{dir}/keyring"),
        &format!("[osd.{}]\n\tkey = {}\n", osd.id, osd.key),
        0o600,
    )?;
    give_to_ceph(dir).await?;
    let id = osd.id.to_string();
    cmd::run_ok(
        "ceph-osd",
        &[
            "-i",
            &id,
            "--mkfs",
            "--osd-uuid",
            &osd.uuid,
            "--setuser",
            "ceph",
            "--setgroup",
            "ceph",
        ],
        &[],
    )
    .await?;
    write_file(&format!("{dir}/{DONE_MARKER}"), "", 0o644)?;
    give_to_ceph(dir).await?;
    info!(osd_id = osd.id, device = %device, "Ceph osd created");
    Ok(())
}

async fn ensure_blank_disk(path: &str) -> Result<()> {
    let listing = cmd::stdout("lsblk", &["--noheadings", "--output", "TYPE,FSTYPE", path]).await?;
    if listing.split_whitespace().collect::<Vec<_>>() != ["disk"] {
        bail!("{path} is not a blank disk, refusing to turn it into an osd");
    }
    Ok(())
}

async fn grow_image(id: u32, size_bytes: u64) -> Result<()> {
    let image = image_path(id);
    let current = std::fs::metadata(&image)
        .with_context(|| format!("osd image {image:?} is missing"))?
        .len();
    if current >= size_bytes {
        return Ok(());
    }
    systemctl("stop", &osd_unit(id)).await?;
    loop_image::ensure_len(&image, size_bytes).await?;
    loop_image::attach(&image).await?;
    let dir = osd_dir(id);
    cmd::run_ok(
        "ceph-bluestore-tool",
        &["bluefs-bdev-expand", "--path", &dir],
        &[],
    )
    .await?;
    give_to_ceph(&dir).await?;
    info!(osd_id = id, size_bytes, "Ceph osd image grown");
    Ok(())
}

pub async fn attach_for_unit(id: Option<String>) -> Result<()> {
    let id: u32 = id
        .context("missing osd id")?
        .parse()
        .context("invalid osd id")?;
    let dir = osd_dir(id);
    let Ok(image) = std::fs::read_to_string(format!("{dir}/{IMAGE_MARKER}")) else {
        return Ok(());
    };
    let device = loop_image::attach(Path::new(image.trim())).await?;
    let block = format!("{dir}/block");
    if std::fs::read_link(&block).ok().as_deref() != Some(Path::new(&device)) {
        std::fs::remove_file(&block).with_context(|| format!("Failed to replace {block}"))?;
        std::os::unix::fs::symlink(&device, &block)
            .with_context(|| format!("Failed to link {device} into {dir}"))?;
    }
    Ok(())
}

pub async fn remove_stale(plan: &CephNodePlan) {
    let keep = plan.osd.as_ref().map(|osd| osd.id);
    for id in local_ids(OSD_ROOT)
        .iter()
        .filter_map(|id| id.parse::<u32>().ok())
    {
        if Some(id) == keep {
            continue;
        }
        if let Err(e) = retire(id).await {
            warn!(osd_id = id, error = %e, "Failed to retire ceph osd");
        }
    }
}

async fn retire(id: u32) -> Result<()> {
    systemctl("stop", &osd_unit(id)).await?;
    let dir = osd_dir(id);
    match std::fs::read_to_string(format!("{dir}/{IMAGE_MARKER}")) {
        Ok(image) => {
            let image = Path::new(image.trim());
            for device in loop_image::devices_of(image).await? {
                loop_image::detach(&device).await?;
            }
            std::fs::remove_file(image).with_context(|| format!("Failed to remove {image:?}"))?;
        }
        Err(_) => {
            let device = std::fs::read_link(format!("{dir}/block"))
                .with_context(|| format!("{dir} has no block device"))?;
            cmd::run_ok("wipefs", &["--all", &device.to_string_lossy()], &[]).await?;
        }
    }
    std::fs::remove_dir_all(&dir).with_context(|| format!("Failed to remove {dir}"))?;
    info!(osd_id = id, "Retired ceph osd removed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeTools;

    #[test]
    fn file_osds_live_on_the_data_partition() {
        assert_eq!(
            image_path(7),
            PathBuf::from("/var/lib/csfx-data/ceph/osd-7.img")
        );
    }

    #[tokio::test]
    async fn only_blank_disks_become_osds() {
        {
            let _tools = FakeTools::install(&[("lsblk", "echo disk")]);
            ensure_blank_disk("/dev/vdc").await.unwrap();
        }
        for listing in ["echo disk ext4", "echo part", "printf 'disk\\npart\\n'"] {
            let _tools = FakeTools::install(&[("lsblk", listing)]);
            assert!(ensure_blank_disk("/dev/vdc").await.is_err(), "{listing}");
        }
    }
}
