//! Equalizer profiles saved by OpenSCQ30 v1, which kept them in config.toml. The importer
//! preserves the file format used by the former OpenSCQ30 desktop client.

use std::{collections::HashMap, path::Path};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
struct LegacyConfig {
    equalizer_custom_profiles: HashMap<String, LegacyEqualizerProfile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LegacyEqualizerProfile {
    // not renamed to volume_adjustments to keep backwards compatibility with old settings files
    pub volume_offsets: Vec<i16>,
}

/// The v1 profiles by name, sorted, or none when there is no v1 config file.
pub async fn equalizer_profiles(
    config_dir: &Path,
) -> anyhow::Result<Vec<(String, LegacyEqualizerProfile)>> {
    let text = match tokio::fs::read_to_string(config_dir.join("config.toml")).await {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err.into()),
    };
    let config: LegacyConfig = toml::from_str(&text)?;
    let mut profiles: Vec<_> = config.equalizer_custom_profiles.into_iter().collect();
    profiles.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_v1_profiles_and_nothing_without_the_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(equalizer_profiles(dir.path()).await.unwrap().is_empty());
        std::fs::write(
            dir.path().join("config.toml"),
            "[equalizer_custom_profiles.b]\nvolume_offsets = [1, 2]\n[equalizer_custom_profiles.a]\nvolume_offsets = [3]\n",
        )
        .unwrap();
        let profiles = equalizer_profiles(dir.path()).await.unwrap();
        assert_eq!(
            vec!["a", "b"],
            profiles
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
        );
        assert_eq!(vec![1, 2], profiles[1].1.volume_offsets);
    }
}
