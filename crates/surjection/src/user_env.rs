//! The user environment the CLI writes (#58): `HKCU\Environment` on
//! Windows, `not_supported_on_os` elsewhere.
//!
//! Debug builds also read `SURJECTION_TEST_USER_ENV`: when set to an
//! absolute path, a JSON file there (`{"vars": {"<NAME>": "<value>"},
//! "broadcasts": N}`) stands in for the registry and the broadcast, so CLI
//! tests never touch the real user environment. A release build with the
//! variable set refuses every call instead, as the test keyring does.

use std::sync::Arc;

use surjection_core::secrets::SecretValue;
use surjection_core::secrets::user_env::{self, UserEnvBackend};
use surjection_core::{CoreError, Env, ErrorCode, brand};

/// The user environment for this process.
pub fn backend(env: &Env) -> Arc<dyn UserEnvBackend> {
    let Some(value) = env.var(brand::TEST_USER_ENV_ENV_VAR) else {
        return user_env::os_backend();
    };
    #[cfg(debug_assertions)]
    {
        let path = std::path::PathBuf::from(value);
        if path.is_absolute() {
            return Arc::new(test_file::FileUserEnv { path });
        }
    }
    let _ = value;
    Arc::new(Refused)
}

/// Every call fails: the test variable is set where it cannot be honored.
struct Refused;

impl Refused {
    fn refuse<T>(&self) -> Result<T, CoreError> {
        Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!(
                "{} is set; only debug builds read it, with an absolute path, and the user \
                 environment is not used while it is set",
                brand::TEST_USER_ENV_ENV_VAR
            ),
        ))
    }
}

impl UserEnvBackend for Refused {
    fn name(&self) -> &str {
        "refused user environment"
    }

    fn get(&self, _: &str) -> Result<Option<SecretValue>, CoreError> {
        self.refuse()
    }

    fn set(&self, _: &str, _: &SecretValue) -> Result<(), CoreError> {
        self.refuse()
    }

    fn remove(&self, _: &str) -> Result<bool, CoreError> {
        self.refuse()
    }

    fn broadcast(&self) -> Result<(), CoreError> {
        self.refuse()
    }
}

#[cfg(debug_assertions)]
mod test_file {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde_json::{Value, json};
    use surjection_core::secrets::SecretValue;
    use surjection_core::secrets::user_env::UserEnvBackend;
    use surjection_core::{CoreError, ErrorCode};

    /// A user environment kept in a JSON file (debug builds, tests only).
    pub struct FileUserEnv {
        pub path: PathBuf,
    }

    #[derive(Default)]
    struct State {
        vars: BTreeMap<String, String>,
        broadcasts: u64,
    }

    fn failed(err: impl std::fmt::Display) -> CoreError {
        CoreError::new(
            ErrorCode::IoError,
            format!("test user environment file: {err}"),
        )
    }

    impl FileUserEnv {
        fn load(&self) -> Result<State, CoreError> {
            let text = match std::fs::read_to_string(&self.path) {
                Ok(text) => text,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(State::default());
                }
                Err(err) => return Err(failed(err)),
            };
            let doc: Value = serde_json::from_str(&text).map_err(failed)?;
            let vars = doc["vars"]
                .as_object()
                .map(|vars| {
                    vars.iter()
                        .filter_map(|(name, value)| {
                            Some((name.clone(), value.as_str()?.to_owned()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(State {
                vars,
                broadcasts: doc["broadcasts"].as_u64().unwrap_or(0),
            })
        }

        fn save(&self, state: &State) -> Result<(), CoreError> {
            let doc = json!({ "vars": state.vars, "broadcasts": state.broadcasts });
            let text = serde_json::to_string_pretty(&doc).expect("a map serializes");
            std::fs::write(&self.path, text).map_err(failed)
        }
    }

    /// Windows compares names without case.
    fn key_of(state: &State, name: &str) -> Option<String> {
        state
            .vars
            .keys()
            .find(|known| known.eq_ignore_ascii_case(name))
            .cloned()
    }

    impl UserEnvBackend for FileUserEnv {
        fn name(&self) -> &str {
            "test user environment file"
        }

        fn get(&self, name: &str) -> Result<Option<SecretValue>, CoreError> {
            let mut state = self.load()?;
            Ok(key_of(&state, name)
                .and_then(|key| state.vars.remove(&key))
                .map(SecretValue::new))
        }

        fn set(&self, name: &str, value: &SecretValue) -> Result<(), CoreError> {
            let mut state = self.load()?;
            if let Some(key) = key_of(&state, name) {
                state.vars.remove(&key);
            }
            state
                .vars
                .insert(name.to_owned(), value.expose().to_owned());
            self.save(&state)
        }

        fn remove(&self, name: &str) -> Result<bool, CoreError> {
            let mut state = self.load()?;
            let Some(key) = key_of(&state, name) else {
                return Ok(false);
            };
            state.vars.remove(&key);
            self.save(&state)?;
            Ok(true)
        }

        fn broadcast(&self) -> Result<(), CoreError> {
            let mut state = self.load()?;
            state.broadcasts += 1;
            self.save(&state)
        }
    }
}
