use std::borrow::Cow;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Select {
    pub options: Vec<Cow<'static, str>>,
    pub localized_options: Vec<String>,
}
