//! Dynamic `#!ipxe` boot script generation for Kairos netboot profiles.

use negentropy_core::{ApplianceSettings, BootMode, DeploymentProfile, KairosImage};

/// Builds the HTTP/HTTPS base URL advertised to iPXE and Kairos clients.
pub fn advertised_base_url(settings: &ApplianceSettings, force_http: bool) -> String {
    if settings.enable_tls && settings.prefer_caddy && !force_http {
        format!("https://{}:{}", settings.advertise_ip, settings.https_port)
    } else {
        format!("http://{}:{}", settings.advertise_ip, settings.http_port)
    }
}

/// Renders an iPXE script for the given deployment profile and ready Kairos image.
///
/// Stage-1 iPXE boot uses HTTP by default for broad UEFI/iPXE compatibility, while `config_url`
/// can use HTTPS when TLS is enabled (or HTTP when running without TLS).
pub fn render_ipxe_script(
    settings: &ApplianceSettings,
    profile: &DeploymentProfile,
    image: &KairosImage,
) -> String {
    // Stage-1 iPXE firmware in many builds omits TLS CA bundles; serve kernel/initrd/squashfs over
    // the Caddy HTTP listener and pass config_url cleanly.
    let artifact_base = advertised_base_url(settings, true);
    let mode_flag = match profile.boot_mode {
        BootMode::Install => "netboot install-mode",
        BootMode::Live => "netboot",
    };

    let extra_cmdline = profile
        .extra_kernel_cmdline
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!(" {s}"))
        .unwrap_or_default();

    format!(
        "#!ipxe\n\
        set base-url {artifact_base}\n\
        set kernel-url ${{base-url}}/artifacts/{image_id}/kairos-kernel\n\
        set initrd-url ${{base-url}}/artifacts/{image_id}/kairos-initrd\n\
        set rootfs-url ${{base-url}}/artifacts/{image_id}/kairos.squashfs\n\
        set config-url ${{base-url}}/cloud-config/{profile_id}.yaml\n\
        echo Negentropy iPXE Boot -> Profile: {profile_name} ({mode})\n\
        kernel ${{kernel-url}} initrd=kairos-initrd rd.neednet=1 ip=dhcp rd.cos.disable root=live:${{rootfs-url}} {mode_flag} config_url=${{config-url}} console=tty1 console=ttyS0{extra_cmdline}\n\
        initrd ${{initrd-url}}\n\
        boot\n",
        image_id = image.id,
        profile_id = profile.id,
        profile_name = profile.name,
        mode = profile.boot_mode.as_str(),
    )
}

/// Renders a diagnostic iPXE shell fallback when no active Kairos profile is ready yet.
pub fn render_no_profile_script(reason: &str) -> String {
    format!(
        "#!ipxe\n\
        echo [Negentropy] {reason}\n\
        echo Dropping to iPXE shell in 5 seconds...\n\
        sleep 5\n\
        shell\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use negentropy_core::{DistroBase, ImageBuildStatus, KairosVariant};

    #[test]
    fn renders_kairos_install_script() {
        let settings = ApplianceSettings {
            advertise_ip: "10.0.2.2".to_string(),
            http_port: 8080,
            ..ApplianceSettings::default()
        };
        let image = KairosImage {
            id: "img-123".to_string(),
            name: "Debian 12".to_string(),
            distro: DistroBase::Debian,
            base_image: "debian:12".to_string(),
            variant: KairosVariant::Core,
            packages: vec![],
            extra_containerfile_lines: None,
            status: ImageBuildStatus::Ready,
            error_message: None,
            oci_ref: "localhost/negentropy/kairos-debian:12".to_string(),
            artifact_dir: "/tmp/img-123".to_string(),
            kernel_path: Some("/tmp/img-123/kairos-kernel".to_string()),
            initrd_path: Some("/tmp/img-123/kairos-initrd".to_string()),
            squashfs_path: Some("/tmp/img-123/kairos.squashfs".to_string()),
            kernel_sha256: None,
            initrd_sha256: None,
            squashfs_sha256: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let profile = DeploymentProfile {
            id: "prof-abc".to_string(),
            name: "Workstation".to_string(),
            image_id: "img-123".to_string(),
            boot_mode: BootMode::Install,
            cloud_config_yaml: "#cloud-config\n".to_string(),
            extra_kernel_cmdline: Some("quiet".to_string()),
            is_default: true,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let script = render_ipxe_script(&settings, &profile, &image);
        assert!(script.starts_with("#!ipxe\n"));
        assert!(script.contains("http://10.0.2.2:8080"));
        assert!(script.contains("netboot install-mode"));
        assert!(script.contains("set config-url ${base-url}/cloud-config/prof-abc.yaml"));
        assert!(script.contains("config_url=${config-url}"));
        assert!(script.contains("console=ttyS0 quiet"));
    }
}
