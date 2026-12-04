//! Kairos cloud-config YAML template and validation helpers.

use negentropy_core::NegentropyError;
use serde_yaml::Value;

/// Validates that a `cloud-config.yaml` payload is syntactically valid YAML mapping.
pub fn validate_cloud_config(yaml_str: &str) -> Result<(), NegentropyError> {
    let trimmed = yaml_str.trim();
    if trimmed.is_empty() {
        return Err(NegentropyError::Validation(
            "cloud-config YAML cannot be empty".to_string(),
        ));
    }
    let parsed: Value = serde_yaml::from_str(trimmed)
        .map_err(|e| NegentropyError::Validation(format!("invalid cloud-config YAML: {e}")))?;
    if !parsed.is_mapping() {
        return Err(NegentropyError::Validation(
            "cloud-config root must be a YAML mapping".to_string(),
        ));
    }
    Ok(())
}

/// Returns a sensible default declarative Kairos `cloud-config.yaml` for Debian iPXE installs.
pub fn default_kairos_cloud_config(hostname: &str) -> String {
    format!(
        "#cloud-config\n\
        hostname: {hostname}\n\
        \n\
        install:\n\
          auto: true\n\
          reboot: true\n\
          poweroff: false\n\
        \n\
        users:\n\
          - name: kairos\n\
            groups:\n\
              - admin\n\
            lock_passwd: false\n\
            passwd: kairos\n\
        \n\
        stages:\n\
          boot:\n\
            - name: \"Negentropy provisioning marker\"\n\
              commands:\n\
                - \"echo 'Provisioned by Negentropy Kairos Engine' > /etc/issue.net\"\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_default_cloud_config() {
        let cfg = default_kairos_cloud_config("negentropy-node-01");
        assert!(validate_cloud_config(&cfg).is_ok());
        assert!(validate_cloud_config("not: [valid: yaml").is_err());
        assert!(validate_cloud_config("- list_not_map").is_err());
    }
}
