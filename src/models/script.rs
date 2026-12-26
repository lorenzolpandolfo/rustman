use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScriptConfig {
    #[serde(default)]
    pub pre_request: String,
    #[serde(default)]
    pub post_response: String,
}

impl ScriptConfig {
    pub fn is_empty(&self) -> bool {
        self.pre_request.trim().is_empty() && self.post_response.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptTestResult {
    pub name: String,
    pub passed: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptLogEntry {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptRunReport {
    pub tests: Vec<ScriptTestResult>,
    pub logs: Vec<ScriptLogEntry>,
    pub errors: Vec<String>,
}

impl ScriptRunReport {
    pub fn passed_tests(&self) -> usize {
        self.tests.iter().filter(|t| t.passed).count()
    }

    pub fn failed_tests(&self) -> usize {
        self.tests.iter().filter(|t| !t.passed).count()
    }

    pub fn is_empty(&self) -> bool {
        self.tests.is_empty() && self.logs.is_empty() && self.errors.is_empty()
    }

    pub fn merge(&mut self, other: ScriptRunReport) {
        self.tests.extend(other.tests);
        self.logs.extend(other.logs);
        self.errors.extend(other.errors);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VariableMutations {
    pub set_globals: Vec<(String, String)>,
    pub unset_globals: Vec<String>,
    pub set_collection_vars: Vec<(String, String)>,
    pub unset_collection_vars: Vec<String>,
}

impl VariableMutations {
    pub fn is_empty(&self) -> bool {
        self.set_globals.is_empty()
            && self.unset_globals.is_empty()
            && self.set_collection_vars.is_empty()
            && self.unset_collection_vars.is_empty()
    }

    pub fn merge(&mut self, other: VariableMutations) {
        self.set_globals.extend(other.set_globals);
        self.unset_globals.extend(other.unset_globals);
        self.set_collection_vars.extend(other.set_collection_vars);
        self.unset_collection_vars.extend(other.unset_collection_vars);
    }
}
