//! Who is signed in to an account folder, from Claude Code's `.claude.json`: its two ids, and the email and plan it shows.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::AccountId;

// The ids compare logins; the email and plan are only shown. Nothing else of the account is read.
#[derive(Deserialize)]
struct SignedIn {
    #[serde(rename = "accountUuid")]
    account: Option<String>,
    #[serde(rename = "organizationUuid")]
    organization: Option<String>,
    #[serde(rename = "emailAddress")]
    email: Option<String>,
    #[serde(rename = "planDisplayName")]
    plan: Option<String>,
}

#[derive(Deserialize)]
struct Config {
    #[serde(rename = "oauthAccount")]
    signed_in: Option<SignedIn>,
}

/// The login and organization a folder is signed in to; `None` for a folder never signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub account: String,
    pub organization: Option<String>,
    /// For display only, as Claude Code saved them.
    pub email: Option<String>,
    pub plan: Option<String>,
}

impl Login {
    /// Changes when the folder signs in to another login or organization, without the ids leaving the core.
    pub fn mark(&self) -> String {
        let mut hasher = DefaultHasher::new();
        (&self.account, &self.organization).hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    /// "email · Plan"; `None` when Claude Code saved neither.
    pub fn shown(&self) -> Option<String> {
        let parts: Vec<&str> = [self.email.as_deref(), self.plan.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// Read from the account's `.claude.json`; a missing or unreadable file is a folder never signed in.
pub fn read(config_file: &Path) -> Option<Login> {
    let config: Config = serde_json::from_slice(&fs::read(config_file).ok()?).ok()?;
    let signed_in = config.signed_in?;
    let shown = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
    Some(Login {
        account: signed_in.account.filter(|a| !a.is_empty())?,
        organization: signed_in.organization.filter(|o| !o.is_empty()),
        email: shown(signed_in.email),
        plan: shown(signed_in.plan),
    })
}

/// What the Accounts screen and Move need to know about one account's login, with no id leaving the core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginFacts {
    pub id: AccountId,
    /// The first account signed in to the same login, when this one is a second door to it.
    pub same_as: Option<AccountId>,
    /// Accounts with the same number are in one organization; `None` when unknown.
    pub organization: Option<u32>,
}

/// Each account's facts, in order, from its login (or `None` when never signed in).
pub fn facts(logins: &[(AccountId, Option<Login>)]) -> Vec<LoginFacts> {
    let mut organizations: Vec<&str> = Vec::new();
    logins
        .iter()
        .enumerate()
        .map(|(at, (id, login))| {
            let same_as = login.as_ref().and_then(|login| {
                logins[..at]
                    .iter()
                    .find(|(_, earlier)| {
                        earlier.as_ref().is_some_and(|e| e.account == login.account)
                    })
                    .map(|(earlier, _)| *earlier)
            });
            let organization = login
                .as_ref()
                .and_then(|l| l.organization.as_deref())
                .map(|org| {
                    let index = organizations
                        .iter()
                        .position(|o| *o == org)
                        .unwrap_or_else(|| {
                            organizations.push(org);
                            organizations.len() - 1
                        });
                    u32::try_from(index).unwrap_or(u32::MAX)
                });
            LoginFacts {
                id: *id,
                same_as,
                organization,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(account: &str, organization: &str) -> Option<Login> {
        Some(Login {
            account: account.to_owned(),
            organization: Some(organization.to_owned()),
            email: None,
            plan: None,
        })
    }

    fn read_text(name: &str, text: &str) -> Option<Login> {
        let dir =
            std::env::temp_dir().join(format!("cerberus-login-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".claude.json");
        fs::write(&file, text).unwrap();
        let read = read(&file);
        let _ = fs::remove_dir_all(&dir);
        read
    }

    #[test]
    fn the_ids_email_and_plan_are_read_and_a_folder_never_signed_in_has_none() {
        let signed = read_text(
            "signed",
            r#"{"oauthAccount":{"accountUuid":"a1","organizationUuid":"o1","emailAddress":"x@example.com",
                "planDisplayName":"Team","fullName":"Not Read"}}"#,
        );
        let never = read_text("never", r#"{"numStartups":3}"#);
        let missing = read(&std::env::temp_dir().join("cerberus-login-absent.json"));

        let expected = Login {
            email: Some("x@example.com".to_owned()),
            plan: Some("Team".to_owned()),
            ..login("a1", "o1").unwrap()
        };
        assert_eq!(
            signed.as_ref().and_then(Login::shown).as_deref(),
            Some("x@example.com · Team")
        );
        assert_eq!(signed, Some(expected));
        assert_eq!(never, None);
        assert_eq!(missing, None);
    }

    #[test]
    fn a_login_saved_without_its_email_or_plan_shows_what_there_is() {
        let only_email = read_text(
            "email",
            r#"{"oauthAccount":{"accountUuid":"a1","emailAddress":"x@example.com"}}"#,
        );
        let neither = read_text("neither", r#"{"oauthAccount":{"accountUuid":"a1"}}"#);

        assert_eq!(
            only_email.and_then(|l| l.shown()).as_deref(),
            Some("x@example.com")
        );
        assert_eq!(neither.and_then(|l| l.shown()), None);
    }

    #[test]
    fn the_mark_changes_with_the_login_or_organization_only() {
        let a = login("a1", "o1").unwrap();
        let shown = Login {
            email: Some("x@example.com".to_owned()),
            ..a.clone()
        };

        assert_eq!(a.mark(), shown.mark());
        assert_ne!(a.mark(), login("a2", "o1").unwrap().mark());
        assert_ne!(a.mark(), login("a1", "o2").unwrap().mark());
    }

    #[test]
    fn a_second_folder_on_one_login_points_at_the_first_and_organizations_are_numbered() {
        let facts = facts(&[
            (0, login("a1", "o1")),
            (1, None),
            (2, login("a2", "o2")),
            (3, login("a1", "o1")),
        ]);

        let same: Vec<_> = facts.iter().map(|f| f.same_as).collect();
        let orgs: Vec<_> = facts.iter().map(|f| f.organization).collect();
        assert_eq!(same, [None, None, None, Some(0)]);
        assert_eq!(orgs, [Some(0), None, Some(1), Some(0)]);
    }
}
