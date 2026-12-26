use boa_engine::{Context, Source};
use serde::{Deserialize, Serialize};

use crate::models::http::{HttpHeader, HttpRequestData, HttpResponseData};
use crate::models::script::{ScriptLogEntry, ScriptRunReport, ScriptTestResult, VariableMutations};
use crate::models::variable::Variable;

const LOOP_ITERATION_LIMIT: u64 = 100_000;
const RECURSION_LIMIT: usize = 128;

const PM_PRELUDE: &str = r#"
(function() {
  const init = __RUSTMAN_INIT;
  const globalMap = Object.assign({}, init.globals || {});
  const colMap = Object.assign({}, init.collection_vars || {});
  const setGlobals = [];
  const unsetGlobals = [];
  const setCol = [];
  const unsetCol = [];
  const tests = [];
  const logs = [];

  const reqHeaders = (init.request.headers || []).map(h => ({
    key: String(h.name || ''),
    value: String(h.value || '')
  }));
  const resHeaders = init.response
    ? (init.response.headers || []).map(h => ({
        key: String(h.name || ''),
        value: String(h.value || '')
      }))
    : [];

  function formatArg(arg) {
    if (typeof arg === 'string') return arg;
    if (arg === undefined) return 'undefined';
    if (arg === null) return 'null';
    if (typeof arg === 'object') {
      try { return JSON.stringify(arg); } catch (_) { return String(arg); }
    }
    return String(arg);
  }

  function pushLog(level, args) {
    const parts = [];
    for (let i = 0; i < args.length; i++) parts.push(formatArg(args[i]));
    logs.push({ level: level, message: parts.join(' ') });
  }

  globalThis.console = {
    log: function() { pushLog('log', arguments); },
    info: function() { pushLog('info', arguments); },
    warn: function() { pushLog('warn', arguments); },
    error: function() { pushLog('error', arguments); }
  };

  function makeHeaderBag(list, mutable) {
    return {
      get: function(name) {
        const target = String(name || '').toLowerCase();
        for (let i = list.length - 1; i >= 0; i--) {
          if (list[i].key.toLowerCase() === target) return list[i].value;
        }
        return undefined;
      },
      has: function(name) {
        const target = String(name || '').toLowerCase();
        return list.some(h => h.key.toLowerCase() === target);
      },
      add: function(entry) {
        if (!mutable || !entry) return;
        list.push({ key: String(entry.key || entry.name || ''), value: String(entry.value ?? '') });
      },
      upsert: function(entry) {
        if (!mutable || !entry) return;
        const key = String(entry.key || entry.name || '');
        const value = String(entry.value ?? '');
        const target = key.toLowerCase();
        const idx = list.findIndex(h => h.key.toLowerCase() === target);
        if (idx >= 0) {
          list[idx].value = value;
        } else {
          list.push({ key: key, value: value });
        }
      },
      remove: function(name) {
        if (!mutable) return;
        const target = String(name || '').toLowerCase();
        for (let i = list.length - 1; i >= 0; i--) {
          if (list[i].key.toLowerCase() === target) list.splice(i, 1);
        }
      },
      all: function() {
        return list.map(h => ({ key: h.key, value: h.value }));
      }
    };
  }

  function deepEqual(a, b) {
    if (a === b) return true;
    if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object') return false;
    if (Array.isArray(a) !== Array.isArray(b)) return false;
    const ka = Object.keys(a);
    const kb = Object.keys(b);
    if (ka.length !== kb.length) return false;
    for (let i = 0; i < ka.length; i++) {
      const k = ka[i];
      if (!Object.prototype.hasOwnProperty.call(b, k)) return false;
      if (!deepEqual(a[k], b[k])) return false;
    }
    return true;
  }

  function typeOfValue(v) {
    if (v === null) return 'null';
    if (Array.isArray(v)) return 'array';
    return typeof v;
  }

  function makeExpect(actual) {
    let negated = false;
    function assertCond(ok, msg, negMsg) {
      const pass = negated ? !ok : ok;
      if (!pass) {
        throw new Error(negated ? negMsg : msg);
      }
      return api;
    }
    function checkType(expected) {
      const t = typeOfValue(actual);
      const e = String(expected || '').toLowerCase();
      return assertCond(
        t === e,
        'Expected type ' + e + ' but got ' + t,
        'Expected type not to be ' + e
      );
    }
    function checkLength(expected) {
      const len = actual && typeof actual.length === 'number' ? actual.length : undefined;
      return assertCond(
        len === expected,
        'Expected length ' + expected + ' but got ' + len,
        'Expected length not to be ' + expected
      );
    }
    function checkInclude(needle) {
      let ok = false;
      if (typeof actual === 'string') {
        ok = actual.indexOf(String(needle)) >= 0;
      } else if (Array.isArray(actual)) {
        ok = actual.some(item => deepEqual(item, needle));
      } else if (actual && typeof actual === 'object') {
        ok = Object.keys(needle || {}).every(k => deepEqual(actual[k], needle[k]));
      }
      return assertCond(
        ok,
        'Expected ' + formatArg(actual) + ' to include ' + formatArg(needle),
        'Expected ' + formatArg(actual) + ' not to include ' + formatArg(needle)
      );
    }
    function checkEqual(expected) {
      return assertCond(
        actual === expected,
        'Expected ' + formatArg(actual) + ' to equal ' + formatArg(expected),
        'Expected ' + formatArg(actual) + ' not to equal ' + formatArg(expected)
      );
    }
    const api = {
      equal: checkEqual,
      equals: checkEqual,
      eq: checkEqual,
      eql: function(expected) {
        return assertCond(
          deepEqual(actual, expected),
          'Expected ' + formatArg(actual) + ' to deeply equal ' + formatArg(expected),
          'Expected ' + formatArg(actual) + ' not to deeply equal ' + formatArg(expected)
        );
      },
      a: checkType,
      an: checkType,
      include: checkInclude,
      includes: checkInclude,
      contain: checkInclude,
      contains: checkInclude,
      property: function(key, val) {
        const has = actual !== null && actual !== undefined && Object.prototype.hasOwnProperty.call(actual, key);
        if (arguments.length === 1) {
          return assertCond(
            has,
            'Expected object to have property ' + key,
            'Expected object not to have property ' + key
          );
        }
        const ok = has && deepEqual(actual[key], val);
        return assertCond(
          ok,
          'Expected property ' + key + ' to equal ' + formatArg(val) + ' but got ' + formatArg(has ? actual[key] : undefined),
          'Expected property ' + key + ' not to equal ' + formatArg(val)
        );
      },
      lengthOf: checkLength,
      length: checkLength,
      above: function(n) {
        return assertCond(actual > n, 'Expected ' + actual + ' > ' + n, 'Expected ' + actual + ' <= ' + n);
      },
      gt: function(n) {
        return assertCond(actual > n, 'Expected ' + actual + ' > ' + n, 'Expected ' + actual + ' <= ' + n);
      },
      below: function(n) {
        return assertCond(actual < n, 'Expected ' + actual + ' < ' + n, 'Expected ' + actual + ' >= ' + n);
      },
      lt: function(n) {
        return assertCond(actual < n, 'Expected ' + actual + ' < ' + n, 'Expected ' + actual + ' >= ' + n);
      },
      least: function(n) {
        return assertCond(actual >= n, 'Expected ' + actual + ' >= ' + n, 'Expected ' + actual + ' < ' + n);
      },
      gte: function(n) {
        return assertCond(actual >= n, 'Expected ' + actual + ' >= ' + n, 'Expected ' + actual + ' < ' + n);
      },
      most: function(n) {
        return assertCond(actual <= n, 'Expected ' + actual + ' <= ' + n, 'Expected ' + actual + ' > ' + n);
      },
      lte: function(n) {
        return assertCond(actual <= n, 'Expected ' + actual + ' <= ' + n, 'Expected ' + actual + ' > ' + n);
      },
      oneOf: function(arr) {
        const ok = Array.isArray(arr) && arr.some(item => deepEqual(item, actual));
        return assertCond(
          ok,
          'Expected ' + formatArg(actual) + ' to be one of ' + formatArg(arr),
          'Expected ' + formatArg(actual) + ' not to be one of ' + formatArg(arr)
        );
      },
      match: function(re) {
        const ok = typeof actual === 'string' && re.test(actual);
        return assertCond(ok, 'Expected ' + actual + ' to match ' + re, 'Expected ' + actual + ' not to match ' + re);
      }
    };
    const chainWords = ['to', 'be', 'been', 'is', 'that', 'which', 'and', 'has', 'have', 'with', 'at', 'of', 'same', 'but', 'does', 'still'];
    chainWords.forEach(word => {
      Object.defineProperty(api, word, {
        get: function() { return api; }
      });
    });
    Object.defineProperty(api, 'not', {
      get: function() {
        negated = !negated;
        return api;
      }
    });
    Object.defineProperty(api, 'true', {
      get: function() { return assertCond(actual === true, 'Expected true but got ' + formatArg(actual), 'Expected not true'); }
    });
    Object.defineProperty(api, 'false', {
      get: function() { return assertCond(actual === false, 'Expected false but got ' + formatArg(actual), 'Expected not false'); }
    });
    Object.defineProperty(api, 'null', {
      get: function() { return assertCond(actual === null, 'Expected null but got ' + formatArg(actual), 'Expected not null'); }
    });
    Object.defineProperty(api, 'undefined', {
      get: function() { return assertCond(actual === undefined, 'Expected undefined but got ' + formatArg(actual), 'Expected not undefined'); }
    });
    Object.defineProperty(api, 'ok', {
      get: function() { return assertCond(Boolean(actual), 'Expected truthy value', 'Expected falsy value'); }
    });
    Object.defineProperty(api, 'exist', {
      get: function() { return assertCond(actual !== null && actual !== undefined, 'Expected value to exist', 'Expected value not to exist'); }
    });
    Object.defineProperty(api, 'empty', {
      get: function() {
        let isEmpty = false;
        if (actual === null || actual === undefined) isEmpty = true;
        else if (typeof actual === 'string' || Array.isArray(actual)) isEmpty = actual.length === 0;
        else if (typeof actual === 'object') isEmpty = Object.keys(actual).length === 0;
        return assertCond(isEmpty, 'Expected value to be empty', 'Expected value not to be empty');
      }
    });
    return api;
  }

  function makeVarStore(map, sets, unsets) {
    return {
      get: function(key) {
        return Object.prototype.hasOwnProperty.call(map, key) ? map[key] : undefined;
      },
      has: function(key) {
        return Object.prototype.hasOwnProperty.call(map, key);
      },
      set: function(key, value) {
        const k = String(key);
        const v = value === undefined || value === null ? '' : String(value);
        map[k] = v;
        sets.push([k, v]);
      },
      unset: function(key) {
        const k = String(key);
        delete map[k];
        unsets.push(k);
      },
      toObject: function() {
        return Object.assign({}, map);
      }
    };
  }

  const globalsStore = makeVarStore(globalMap, setGlobals, unsetGlobals);
  const collectionStore = makeVarStore(colMap, setCol, unsetCol);

  const reqObj = {
    method: String(init.request.method || 'GET'),
    url: String(init.request.url || ''),
    headers: makeHeaderBag(reqHeaders, true)
  };

  let resObj = undefined;
  if (init.response) {
    const bodyText = String(init.response.body_text || '');
    resObj = {
      code: init.response.status,
      status: String(init.response.status_text || ''),
      responseTime: init.response.duration_ms,
      headers: makeHeaderBag(resHeaders, false),
      text: function() { return bodyText; },
      json: function() { return JSON.parse(bodyText); },
      to: {
        have: {
          status: function(expected) {
            if (typeof expected === 'number' && init.response.status !== expected) {
              throw new Error('Expected status ' + expected + ' but got ' + init.response.status);
            }
            if (typeof expected === 'string' && String(init.response.status_text || '').toLowerCase() !== expected.toLowerCase()) {
              throw new Error('Expected status text ' + expected + ' but got ' + init.response.status_text);
            }
          }
        }
      }
    };
  }

  globalThis.pm = {
    globals: globalsStore,
    collectionVariables: collectionStore,
    environment: collectionStore,
    variables: {
      get: function(key) {
        if (Object.prototype.hasOwnProperty.call(colMap, key)) return colMap[key];
        if (Object.prototype.hasOwnProperty.call(globalMap, key)) return globalMap[key];
        return undefined;
      },
      has: function(key) {
        return Object.prototype.hasOwnProperty.call(colMap, key)
          || Object.prototype.hasOwnProperty.call(globalMap, key);
      },
      set: function(key, value) {
        collectionStore.set(key, value);
      },
      replaceIn: function(template) {
        return String(template || '').replace(/\{\{([^}]+)\}\}/g, function(m, k) {
          const key = String(k).trim();
          const val = globalThis.pm.variables.get(key);
          return val !== undefined ? val : m;
        });
      }
    },
    request: reqObj,
    response: resObj,
    test: function(name, fn) {
      try {
        fn();
        tests.push({ name: String(name), passed: true, error: null });
      } catch (err) {
        tests.push({ name: String(name), passed: false, error: err && err.message ? String(err.message) : String(err) });
      }
    },
    expect: makeExpect
  };

  globalThis.__rustman = {
    exportState: function() {
      return {
        request_url: reqObj.url,
        request_headers: reqHeaders.map(h => ({ name: h.key, value: h.value })),
        set_globals: setGlobals,
        unset_globals: unsetGlobals,
        set_collection_vars: setCol,
        unset_collection_vars: unsetCol,
        tests: tests,
        logs: logs
      };
    }
  };
})();
"#;

#[derive(Serialize)]
struct JsRequestInit {
    method: String,
    url: String,
    headers: Vec<HttpHeader>,
}

#[derive(Serialize)]
struct JsResponseInit {
    status: u16,
    status_text: String,
    headers: Vec<HttpHeader>,
    body_text: String,
    duration_ms: u64,
}

#[derive(Serialize)]
struct JsInitPayload {
    globals: serde_json::Map<String, serde_json::Value>,
    collection_vars: serde_json::Map<String, serde_json::Value>,
    request: JsRequestInit,
    response: Option<JsResponseInit>,
}

#[derive(Deserialize, Default)]
struct JsExportState {
    #[serde(default)]
    request_url: String,
    #[serde(default)]
    request_headers: Vec<HttpHeader>,
    #[serde(default)]
    set_globals: Vec<(String, String)>,
    #[serde(default)]
    unset_globals: Vec<String>,
    #[serde(default)]
    set_collection_vars: Vec<(String, String)>,
    #[serde(default)]
    unset_collection_vars: Vec<String>,
    #[serde(default)]
    tests: Vec<JsTestExport>,
    #[serde(default)]
    logs: Vec<JsLogExport>,
}

#[derive(Deserialize)]
struct JsTestExport {
    name: String,
    passed: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
struct JsLogExport {
    level: String,
    message: String,
}

pub struct PreRequestOutput {
    pub request: HttpRequestData,
    pub globals: Vec<Variable>,
    pub collection_vars: Vec<Variable>,
    pub mutations: VariableMutations,
    pub report: ScriptRunReport,
}

pub struct PostResponseOutput {
    pub globals: Vec<Variable>,
    pub collection_vars: Vec<Variable>,
    pub mutations: VariableMutations,
    pub report: ScriptRunReport,
}

fn vars_to_json_map(vars: &[Variable]) -> serde_json::Map<String, serde_json::Value> {
    let mut map = serde_json::Map::new();
    for var in vars.iter().filter(|v| v.is_active()) {
        map.insert(
            var.key.trim().to_string(),
            serde_json::Value::String(var.value.clone()),
        );
    }
    map
}

fn escape_js_json(raw: &str) -> String {
    raw.replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

pub fn apply_variable_mutations_to_vec(
    vars: &mut Vec<Variable>,
    sets: &[(String, String)],
    unsets: &[String],
) -> bool {
    let mut changed = false;
    for key in unsets {
        let target = key.trim();
        let before = vars.len();
        vars.retain(|v| v.key.trim() != target);
        if vars.len() != before {
            changed = true;
        }
    }
    for (key, value) in sets {
        let target = key.trim();
        if target.is_empty() {
            continue;
        }
        if let Some(existing) = vars.iter_mut().find(|v| v.key.trim() == target) {
            if existing.value != *value || !existing.enabled {
                existing.value = value.clone();
                existing.enabled = true;
                changed = true;
            }
        } else {
            vars.push(Variable::new(target, value.clone()));
            changed = true;
        }
    }
    changed
}

fn execute_scripts(
    scripts: &[String],
    request: &HttpRequestData,
    response: Option<&HttpResponseData>,
    globals: &[Variable],
    collection_vars: &[Variable],
) -> (JsExportState, Vec<String>) {
    let mut context = Context::default();
    context
        .runtime_limits_mut()
        .set_loop_iteration_limit(LOOP_ITERATION_LIMIT);
    context.runtime_limits_mut().set_recursion_limit(RECURSION_LIMIT);

    let init = JsInitPayload {
        globals: vars_to_json_map(globals),
        collection_vars: vars_to_json_map(collection_vars),
        request: JsRequestInit {
            method: request.method.as_str().to_string(),
            url: request.url.clone(),
            headers: request.headers.clone(),
        },
        response: response.map(|resp| JsResponseInit {
            status: resp.status,
            status_text: resp.status_text.clone(),
            headers: resp.headers.clone(),
            body_text: resp.body_text.clone(),
            duration_ms: resp.duration_ms,
        }),
    };

    let init_json = escape_js_json(&serde_json::to_string(&init).unwrap_or_else(|_| "{}".to_string()));
    let bootstrap = format!("const __RUSTMAN_INIT = {init_json};\n{PM_PRELUDE}");
    let mut errors = Vec::new();

    if let Err(err) = context.eval(Source::from_bytes(bootstrap.as_bytes())) {
        errors.push(format!("Script runtime error: {err}"));
        return (JsExportState::default(), errors);
    }

    for script in scripts {
        if script.trim().is_empty() {
            continue;
        }
        let wrapped = format!("(function() {{\n{script}\n}})();");
        if let Err(err) = context.eval(Source::from_bytes(wrapped.as_bytes())) {
            errors.push(err.to_string());
        }
    }

    let exported = match context.eval(Source::from_bytes(
        b"JSON.stringify(__rustman.exportState());",
    )) {
        Ok(value) => match value.to_string(&mut context) {
            Ok(js_str) => serde_json::from_str::<JsExportState>(&js_str.to_std_string_escaped())
                .unwrap_or_default(),
            Err(err) => {
                errors.push(format!("Failed to read script state: {err}"));
                JsExportState::default()
            }
        },
        Err(err) => {
            errors.push(format!("Failed to export script state: {err}"));
            JsExportState::default()
        }
    };

    (exported, errors)
}

fn export_to_report(exported: &JsExportState, errors: Vec<String>) -> (VariableMutations, ScriptRunReport) {
    let mutations = VariableMutations {
        set_globals: exported.set_globals.clone(),
        unset_globals: exported.unset_globals.clone(),
        set_collection_vars: exported.set_collection_vars.clone(),
        unset_collection_vars: exported.unset_collection_vars.clone(),
    };
    let report = ScriptRunReport {
        tests: exported
            .tests
            .iter()
            .map(|t| ScriptTestResult {
                name: t.name.clone(),
                passed: t.passed,
                error: t.error.clone(),
            })
            .collect(),
        logs: exported
            .logs
            .iter()
            .map(|l| ScriptLogEntry {
                level: l.level.clone(),
                message: l.message.clone(),
            })
            .collect(),
        errors,
    };
    (mutations, report)
}

pub fn run_pre_request_scripts(
    scripts: &[String],
    mut request: HttpRequestData,
    mut globals: Vec<Variable>,
    mut collection_vars: Vec<Variable>,
) -> PreRequestOutput {
    if scripts.iter().all(|s| s.trim().is_empty()) {
        return PreRequestOutput {
            request,
            globals,
            collection_vars,
            mutations: VariableMutations::default(),
            report: ScriptRunReport::default(),
        };
    }

    let (exported, errors) = execute_scripts(scripts, &request, None, &globals, &collection_vars);
    if !exported.request_url.is_empty() {
        request.url = exported.request_url.clone();
    }
    request.headers = exported.request_headers.clone();

    let (mutations, report) = export_to_report(&exported, errors);
    apply_variable_mutations_to_vec(&mut globals, &mutations.set_globals, &mutations.unset_globals);
    apply_variable_mutations_to_vec(
        &mut collection_vars,
        &mutations.set_collection_vars,
        &mutations.unset_collection_vars,
    );

    PreRequestOutput {
        request,
        globals,
        collection_vars,
        mutations,
        report,
    }
}

pub fn run_post_response_scripts(
    scripts: &[String],
    request: &HttpRequestData,
    response: &HttpResponseData,
    mut globals: Vec<Variable>,
    mut collection_vars: Vec<Variable>,
) -> PostResponseOutput {
    if scripts.iter().all(|s| s.trim().is_empty()) {
        return PostResponseOutput {
            globals,
            collection_vars,
            mutations: VariableMutations::default(),
            report: ScriptRunReport::default(),
        };
    }

    let (exported, errors) =
        execute_scripts(scripts, request, Some(response), &globals, &collection_vars);
    let (mutations, report) = export_to_report(&exported, errors);
    apply_variable_mutations_to_vec(&mut globals, &mutations.set_globals, &mutations.unset_globals);
    apply_variable_mutations_to_vec(
        &mut collection_vars,
        &mutations.set_collection_vars,
        &mutations.unset_collection_vars,
    );

    PostResponseOutput {
        globals,
        collection_vars,
        mutations,
        report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::http::{HttpMethod, RequestBody};

    fn sample_request() -> HttpRequestData {
        HttpRequestData {
            method: HttpMethod::Post,
            url: "https://example.com/login".to_string(),
            headers: vec![HttpHeader {
                name: "X-Init".to_string(),
                value: "1".to_string(),
            }],
            body: RequestBody::None,
        }
    }

    fn sample_response() -> HttpResponseData {
        HttpResponseData {
            status: 200,
            status_text: "OK".to_string(),
            headers: vec![HttpHeader {
                name: "Content-Type".to_string(),
                value: "application/json".to_string(),
            }],
            body_bytes: br#"{"token":"jwt-42","user":{"name":"alice"}}"#.to_vec(),
            body_text: r#"{"token":"jwt-42","user":{"name":"alice"}}"#.to_string(),
            duration_ms: 25,
            size_bytes: 42,
        }
    }

    #[test]
    fn pre_request_mutates_headers_variables_and_logs() {
        let scripts = vec![
            r#"
            pm.request.headers.upsert({ key: 'X-Custom', value: 'abc' });
            pm.collectionVariables.set('tenant', 'acme');
            pm.globals.set('trace', 't-1');
            console.log('ready', pm.variables.get('tenant'));
            "#
            .to_string(),
        ];

        let out = run_pre_request_scripts(&scripts, sample_request(), Vec::new(), Vec::new());
        assert!(out.report.errors.is_empty());
        assert!(
            out.request
                .headers
                .iter()
                .any(|h| h.name == "X-Custom" && h.value == "abc")
        );
        assert_eq!(out.collection_vars[0].key, "tenant");
        assert_eq!(out.collection_vars[0].value, "acme");
        assert_eq!(out.globals[0].key, "trace");
        assert_eq!(out.report.logs[0].message, "ready acme");
    }

    #[test]
    fn post_response_runs_pm_tests_and_sets_variables() {
        let scripts = vec![
            r#"
            const data = pm.response.json();
            pm.collectionVariables.set('token', data.token);
            pm.test('status is 200', () => {
              pm.response.to.have.status(200);
            });
            pm.test('user matches', () => {
              pm.expect(data.user).to.have.property('name', 'alice');
              pm.expect(data.token).to.be.a('string').and.include('jwt');
            });
            pm.test('intentional failure', () => {
              pm.expect(pm.response.code).to.eql(201);
            });
            "#
            .to_string(),
        ];

        let out = run_post_response_scripts(
            &scripts,
            &sample_request(),
            &sample_response(),
            Vec::new(),
            Vec::new(),
        );
        assert!(out.report.errors.is_empty());
        assert_eq!(out.report.passed_tests(), 2);
        assert_eq!(out.report.failed_tests(), 1);
        assert_eq!(out.collection_vars[0].key, "token");
        assert_eq!(out.collection_vars[0].value, "jwt-42");
    }

    #[test]
    fn infinite_loop_is_halted_by_runtime_limits() {
        let scripts = vec!["console.log('before'); while (true) {}".to_string()];
        let out = run_pre_request_scripts(&scripts, sample_request(), Vec::new(), Vec::new());
        assert!(!out.report.errors.is_empty());
        assert_eq!(out.report.logs[0].message, "before");
    }

    #[test]
    fn chained_scripts_do_not_collide_on_const_declarations() {
        let scripts = vec![
            "const x = 'one'; pm.globals.set('first', x);".to_string(),
            "const x = 'two'; pm.globals.set('second', x);".to_string(),
        ];
        let out = run_pre_request_scripts(&scripts, sample_request(), Vec::new(), Vec::new());
        assert!(out.report.errors.is_empty());
        assert_eq!(out.globals.len(), 2);
        assert_eq!(out.globals[0].value, "one");
        assert_eq!(out.globals[1].value, "two");
    }
}
