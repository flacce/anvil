//! Importer for Jenkins Freestyle `<project>` `config.xml` files.

use std::path::Path;

use ci_common::{ImportJenkinsResponse, JobKind, JobParam, UpsertJobRequest};
use ci_storage::Storage;
use regex::Regex;

pub async fn import_jenkins_home(
    storage: &Storage,
    jenkins_home: &Path,
    overwrite: bool,
) -> ImportJenkinsResponse {
    let mut resp = ImportJenkinsResponse {
        imported: Vec::new(),
        skipped: Vec::new(),
        errors: Vec::new(),
    };

    let jobs_dir = jenkins_home.join("jobs");
    let entries = match std::fs::read_dir(&jobs_dir) {
        Ok(e) => e,
        Err(e) => {
            resp.errors.push(format!("cannot read {}: {e}", jobs_dir.display()));
            return resp;
        }
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let cfg_path = path.join("config.xml");
        if !cfg_path.is_file() {
            continue;
        }
        let job_name = entry.file_name().to_string_lossy().into_owned();
        let xml = match std::fs::read_to_string(&cfg_path) {
            Ok(s) => s,
            Err(e) => {
                resp.errors.push(format!("{job_name}: read failed: {e}"));
                continue;
            }
        };

        let existing = storage.get_job_by_name(&job_name).await.ok().flatten();
        if existing.is_some() && !overwrite {
            resp.skipped.push(job_name);
            continue;
        }

        let req = parse_freestyle_config(&job_name, &xml);
        let res = match existing {
            Some(job) => storage.update_job(job.id, &req).await,
            None => storage.create_job(&req).await,
        };
        match res {
            Ok(_) => resp.imported.push(job_name),
            Err(e) => resp.errors.push(format!("{job_name}: {e}")),
        }
    }

    resp
}

pub fn parse_freestyle_config(name: &str, xml: &str) -> UpsertJobRequest {
    let git_url = extract_tag(xml, "url")
        .filter(|u| u.starts_with("http") || u.starts_with("git@"));
    let git_branch = extract_tag_in_block(xml, "hudson.plugins.git.BranchSpec", "name")
        .map(|b| {
            b.trim_start_matches("*/")
                .trim_start_matches("refs/heads/")
                .trim_start_matches("refs/remotes/origin/")
                .to_string()
        })
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "dev".to_string());

    let description = extract_project_description(xml).unwrap_or_default();
    let disabled = extract_tag(xml, "disabled")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let maven_args = extract_tag_in_block(xml, "hudson.tasks.Maven", "targets");
    let shell_script = extract_all_tags_in_block(xml, "hudson.tasks.Shell", "command").join("\n\n");

    let days_to_keep = extract_tag(xml, "daysToKeep")
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(7);
    let num_to_keep = extract_tag(xml, "numToKeep")
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(10);

    let kind = if maven_args.is_some() {
        JobKind::Maven
    } else if name.contains("web") || name.contains("website") || name.contains("小程序") {
        JobKind::Frontend
    } else {
        JobKind::Shell
    };

    let view_name = infer_view_name(name);

    let mut params = Vec::new();
    if xml.contains("WX_NOTIFY") {
        params.push(JobParam {
            name: "WX_NOTIFY".into(),
            default_value: "true".into(),
            description: "是否发送企业微信构建通知".into(),
        });
    }

    UpsertJobRequest {
        name: name.to_string(),
        view_name,
        description,
        kind,
        enabled: !disabled,
        git_url,
        git_branch,
        maven_args,
        shell_script,
        ssh_target_id: None,
        params,
        days_to_keep,
        num_to_keep,
        timeout_secs: 1800,
        wx_notify: true,
        wx_webhook: None,
        notify_channel_ids: Vec::new(),
    }
}

fn infer_view_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("web") || lower.contains("h5") || lower.contains("ui") || lower.contains("website") {
        "frontend".into()
    } else if lower.contains("api") || lower.contains("gateway") || lower.contains("module") || lower.contains("service") || lower.contains("backend") {
        "backend".into()
    } else if lower.contains("ai") {
        "ai".into()
    } else {
        "ops".into()
    }
}

fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let pattern = format!(r"(?s)<{tag}(?:\s+[^>/]*)?>(.*?)</{tag}>");
    let re = Regex::new(&pattern).ok()?;
    let raw = re.captures(xml)?.get(1)?.as_str();
    let decoded = unescape_xml(raw.trim());
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

/// Extracts only the top-level `<project><description>...</description>` value,
/// ignoring self-closing `<description/>` and nested parameter descriptions.
fn extract_project_description(xml: &str) -> Option<String> {
    let header_end = ["<keepDependencies", "<properties", "<scm", "<builders"]
        .iter()
        .filter_map(|marker| xml.find(marker))
        .min()
        .unwrap_or(xml.len());
    let header = &xml[..header_end];
    let pattern = r"(?s)<description(?:\s+[^>/]*)?>(.*?)</description>";
    let re = Regex::new(pattern).ok()?;
    let raw = re.captures(header)?.get(1)?.as_str();
    let decoded = unescape_xml(raw.trim());
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

fn extract_tag_in_block(xml: &str, block_tag: &str, inner_tag: &str) -> Option<String> {
    let pattern = format!(r"(?s)<{block_tag}[^>]*>(.*?)</{block_tag}>");
    let re = Regex::new(&pattern).ok()?;
    let block = re.captures(xml)?.get(1)?.as_str();
    extract_tag(block, inner_tag)
}

fn extract_all_tags_in_block(xml: &str, block_tag: &str, inner_tag: &str) -> Vec<String> {
    let pattern = format!(r"(?s)<{block_tag}[^>]*>(.*?)</{block_tag}>");
    let Ok(re) = Regex::new(&pattern) else {
        return Vec::new();
    };
    re.captures_iter(xml)
        .filter_map(|cap| extract_tag(cap.get(1)?.as_str(), inner_tag))
        .collect()
}

fn unescape_xml(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jenkins_freestyle_xml() {
        let xml = r#"
        <?xml version='1.1' encoding='UTF-8'?>
        <project>
          <description>Sample backend service</description>
          <disabled>false</disabled>
          <properties>
            <hudson.model.ParametersDefinitionProperty>
              <parameterDefinitions>
                <hudson.model.BooleanParameterDefinition>
                  <name>WX_NOTIFY</name>
                </hudson.model.BooleanParameterDefinition>
              </parameterDefinitions>
            </hudson.model.ParametersDefinitionProperty>
          </properties>
          <scm class="hudson.plugins.git.GitSCM">
            <userRemoteConfigs>
              <hudson.plugins.git.UserRemoteConfig>
                <url>https://git.example.com/team/monorepo.git</url>
              </hudson.plugins.git.UserRemoteConfig>
            </userRemoteConfigs>
            <branches>
              <hudson.plugins.git.BranchSpec>
                <name>*/test</name>
              </hudson.plugins.git.BranchSpec>
            </branches>
          </scm>
          <builders>
            <hudson.tasks.Maven>
              <targets>clean package -DskipTests -pl services/demo-api -am</targets>
            </hudson.tasks.Maven>
            <hudson.tasks.Shell>
              <command>cp -p &quot;$WORKSPACE/app.jar&quot; &quot;/work/app.jar&quot;</command>
            </hudson.tasks.Shell>
          </builders>
          <buildWrappers/>
          <daysToKeep>2</daysToKeep>
          <numToKeep>5</numToKeep>
        </project>
        "#;

        let req = parse_freestyle_config("demo-api-service", xml);
        assert_eq!(req.view_name, "backend");
        assert_eq!(req.kind, JobKind::Maven);
        assert_eq!(
            req.git_url.as_deref(),
            Some("https://git.example.com/team/monorepo.git")
        );
        assert_eq!(req.git_branch, "test");
        assert_eq!(req.days_to_keep, 2);
        assert_eq!(req.num_to_keep, 5);
        assert!(req.shell_script.contains("cp -p \"$WORKSPACE/app.jar\""));
        assert_eq!(req.params.len(), 1);
        assert_eq!(req.params[0].name, "WX_NOTIFY");
    }

    #[test]
    fn ignores_self_closing_project_description_and_nested_param_description() {
        let xml = r#"
        <?xml version='1.1' encoding='UTF-8'?>
        <project>
          <description/>
          <keepDependencies>false</keepDependencies>
          <properties>
            <hudson.model.ParametersDefinitionProperty>
              <parameterDefinitions>
                <hudson.model.BooleanParameterDefinition>
                  <name>WX_NOTIFY</name>
                  <description>WeChat notification toggle</description>
                </hudson.model.BooleanParameterDefinition>
              </parameterDefinitions>
            </hudson.model.ParametersDefinitionProperty>
          </properties>
        </project>
        "#;

        let req = parse_freestyle_config("sample-web-app", xml);
        assert_eq!(req.description, "");
    }
}
