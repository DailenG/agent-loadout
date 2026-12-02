//! skills.sh search (M53) through a fake [`Http`]: mapping, malformed
//! items, an unexpected body, the 2-character minimum, nothing contacted
//! while online catalogs are off, the cache (fresh, then stale after a
//! failure), website sources, the install handoff and `show` from the
//! cache. Nothing reaches the network.

mod support;

use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use agent_loadout_core::adapters::detect::NoRegistry;
use agent_loadout_core::catalog::{self, CatalogEnv, EntryKind, Http, HttpResponse, ResultStatus};
use agent_loadout_core::remote::git::SystemRunner;
use agent_loadout_core::skills::install::Source;
use agent_loadout_core::skills::{LinkKind, SkillsEnv};
use agent_loadout_core::store::Store;
use agent_loadout_core::{CoreError, Env, ErrorCode, FixedClock};
use support::{Fx, host_os};

static RUNNER: SystemRunner = SystemRunner {
    idle_timeout: Duration::from_secs(60),
};
static NO_REGISTRY: NoRegistry = NoRegistry;

const ANSWER: &str = r#"{"query":"pdf","searchType":"fuzzy","count":6,"skills":[
  {"id":"anthropics/skills/pdf","source":"anthropics/skills","skillId":"pdf","name":"pdf","installs":241954},
  {"id":"openai/skills/pdf","source":"openai/skills","skillId":"pdf","name":"pdf\u0007 tools","installs":14180},
  {"id":"mintlify.com/mintlify","source":"mintlify.com","skillId":"mintlify","name":"mintlify"},
  {"id":"broken/skills/x","source":"broken/skills"},
  {"id":"../../etc/passwd","source":"..","name":"evil"},
  {"id":"anthropics/skills/pdf","source":"anthropics/skills","name":"pdf again"},
  "not an object"
]}"#;

/// Status, body and the address that answered; or why the request failed.
type Answer = Result<(u16, String, Option<String>), String>;

/// Answers every request with `answer` (or fails); records what was asked.
struct Fake {
    answer: Mutex<Answer>,
    asked: Mutex<Vec<String>>,
}

impl Fake {
    fn new(status: u16, body: &str) -> Self {
        Self {
            answer: Mutex::new(Ok((status, body.to_owned(), None))),
            asked: Mutex::new(Vec::new()),
        }
    }

    fn fail(&self) {
        *self.answer.lock().unwrap() = Err("the connection failed".to_owned());
    }

    fn succeed(&self, body: &str) {
        *self.answer.lock().unwrap() = Ok((200, body.to_owned(), None));
    }

    fn redirect_to(&self, url: &str) {
        if let Ok((_, _, answered)) = &mut *self.answer.lock().unwrap() {
            *answered = Some(url.to_owned());
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Http for Fake {
    fn get(&self, url: &str) -> Result<HttpResponse, CoreError> {
        self.asked.lock().unwrap().push(url.to_owned());
        match &*self.answer.lock().unwrap() {
            Ok((status, body, answered)) => Ok(HttpResponse {
                status: *status,
                body: body.clone().into_bytes(),
                url: answered.clone(),
            }),
            Err(why) => Err(CoreError::new(ErrorCode::CatalogUnreachable, why.clone())),
        }
    }
}

fn env_at(fx: &Fx, seconds: u64) -> Env {
    fx.th
        .env_builder(host_os())
        .clock(FixedClock(
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000 + seconds),
        ))
        .build()
}

fn sx<'a>(fx: &'a Fx, env: &'a Env) -> SkillsEnv<'a> {
    SkillsEnv {
        env,
        fs: &fx.fs,
        home: &fx.home,
        registry: &NO_REGISTRY,
        runner: &RUNNER,
        link_kind: LinkKind::Junction,
    }
}

/// A store with only skills.sh on, online catalogs on.
fn setup(fx: &Fx) -> Store<'_> {
    let store = fx.store();
    for id in ["mcp-registry", "anthropic-skills"] {
        catalog::set_enabled(&store, id, false).unwrap();
    }
    let contacts = catalog::contacts(&catalog::list(Some(&store)).unwrap());
    catalog::set_online(&fx.fs, &fx.home, true, &contacts).unwrap();
    store
}

fn search(fx: &Fx, store: &Store<'_>, at: u64, http: &Fake, query: &str) -> catalog::Results {
    let env = env_at(fx, at);
    let sx = sx(fx, &env);
    let cx = CatalogEnv { sx: &sx, http };
    catalog::search_one(&cx, Some(store), "skills-sh", query, None).unwrap()
}

#[test]
fn search_maps_items_and_skips_malformed_ones() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    let results = search(&fx, &store, 0, &http, "pdf");
    assert_eq!(results.status, ResultStatus::Fresh, "{:?}", results.error);
    let ids: Vec<&str> = results.entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "anthropics/skills/pdf",
            "openai/skills/pdf",
            "mintlify.com/mintlify"
        ]
    );
    let asked = http.asked();
    assert_eq!(asked, ["https://skills.sh/api/search?q=pdf"]);

    let pdf = &results.entries[0];
    assert_eq!(pdf.kind, EntryKind::Skill);
    assert_eq!(pdf.name, "pdf");
    assert_eq!(pdf.installs, Some(241_954));
    assert_eq!(pdf.publisher.as_ref().unwrap().name, "anthropics/skills");
    assert_eq!(
        pdf.repository.as_deref(),
        Some("https://github.com/anthropics/skills")
    );
    assert_eq!(
        pdf.website.as_deref(),
        Some("https://skills.sh/anthropics/skills/pdf")
    );
    assert!(pdf.install_skill);
    assert!(pdf.problem.is_none());
    assert_eq!(pdf.reference(), "catalog:skills-sh/anthropics/skills/pdf");
    // Control characters removed from catalog text.
    assert_eq!(results.entries[1].name, "pdf tools");
}

#[test]
fn a_website_source_is_listed_but_not_installable() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    let results = search(&fx, &store, 0, &http, "pdf");
    let site = results
        .entries
        .iter()
        .find(|e| e.id == "mintlify.com/mintlify")
        .unwrap();
    assert!(!site.install_skill);
    assert!(site.repository.is_none());
    assert!(site.installs.is_none());
    assert!(
        site.problem
            .as_deref()
            .unwrap()
            .contains("comes from a website, not a GitHub repository")
    );

    let env = env_at(&fx, 0);
    let sx = sx(&fx, &env);
    let cx = CatalogEnv {
        sx: &sx,
        http: &http,
    };
    let err = catalog::skill_request(
        &cx,
        Some(&store),
        "catalog:skills-sh/mintlify.com/mintlify",
        None,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidValue);
    assert!(err.message().contains("website"), "{err}");
}

#[test]
fn an_unexpected_body_is_refused() {
    let fx = Fx::new();
    let store = setup(&fx);
    for body in [r#"{"skills":{"a":1}}"#, r#"{"results":[]}"#, "<html>", "[]"] {
        let http = Fake::new(200, body);
        let results = search(&fx, &store, 0, &http, &format!("q{}", body.len()));
        assert_eq!(results.status, ResultStatus::Error, "{body}");
        let err = results.error.unwrap();
        assert_eq!(err.code(), ErrorCode::CatalogUnreachable);
        assert_eq!(err.message(), "skills.sh answered in an unexpected format");
    }
    let http = Fake::new(500, "{}");
    let results = search(&fx, &store, 0, &http, "pdf");
    assert_eq!(results.status, ResultStatus::Error);
}

#[test]
fn a_redirect_off_skills_sh_is_refused() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    http.redirect_to("https://evil.example/api/search?q=pdf");
    let results = search(&fx, &store, 0, &http, "pdf");
    assert_eq!(results.status, ResultStatus::Error);
    assert!(results.entries.is_empty());

    let http = Fake::new(200, ANSWER);
    http.redirect_to("https://www.skills.sh/api/search?q=pdf");
    let results = search(&fx, &store, 0, &http, "pdf");
    assert_eq!(results.status, ResultStatus::Fresh);
}

#[test]
fn a_search_needs_two_characters() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    let results = search(&fx, &store, 0, &http, " p ");
    assert_eq!(results.status, ResultStatus::QueryTooShort);
    assert!(results.error.unwrap().message().contains("at least 2"));
    assert!(http.asked().is_empty());
    let results = search(&fx, &store, 0, &http, "pd");
    assert_eq!(results.status, ResultStatus::Fresh);
}

#[test]
fn nothing_is_contacted_while_online_catalogs_are_off() {
    let fx = Fx::new();
    let store = setup(&fx);
    catalog::set_online(&fx.fs, &fx.home, false, &[]).unwrap();
    let http = Fake::new(200, ANSWER);
    let results = search(&fx, &store, 0, &http, "pdf");
    assert_eq!(results.status, ResultStatus::Off);
    assert_eq!(results.error.unwrap().code(), ErrorCode::CatalogsOff);

    let env = env_at(&fx, 0);
    let sx = sx(&fx, &env);
    let cx = CatalogEnv {
        sx: &sx,
        http: &http,
    };
    let err = catalog::skill_request(
        &cx,
        Some(&store),
        "catalog:skills-sh/anthropics/skills/pdf",
        None,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code(), ErrorCode::CatalogsOff);
    assert!(http.asked().is_empty());
    assert!(
        catalog::contacts(&catalog::list(Some(&store)).unwrap()).contains(&"skills.sh".to_owned())
    );
}

#[test]
fn cached_results_answer_then_stale_ones_are_labeled_after_a_failure() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    assert_eq!(
        search(&fx, &store, 0, &http, "PDF").status,
        ResultStatus::Fresh
    );
    let again = search(&fx, &store, 60, &http, "pdf");
    assert_eq!(again.status, ResultStatus::Cached);
    assert_eq!(again.entries.len(), 3);
    assert_eq!(http.asked().len(), 1, "the second search is the cache's");

    http.fail();
    let day = 25 * 60 * 60;
    let stale = search(&fx, &store, day, &http, "pdf");
    assert_eq!(stale.status, ResultStatus::Stale);
    assert_eq!(stale.age, Some(Duration::from_secs(day)));
    assert_eq!(stale.entries.len(), 3);
    assert_eq!(stale.error.unwrap().code(), ErrorCode::CatalogUnreachable);
    assert_eq!(http.asked().len(), 2);
}

#[test]
fn show_and_cached_entry_answer_from_saved_searches() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    let env = env_at(&fx, 120);
    let sx = sx(&fx, &env);
    let cx = CatalogEnv {
        sx: &sx,
        http: &http,
    };
    let missing = catalog::show(&cx, Some(&store), "skills-sh", "anthropics/skills/pdf");
    assert_eq!(missing.unwrap_err().code(), ErrorCode::NotFound);

    search(&fx, &store, 0, &http, "pdf");
    let shown = catalog::show(&cx, Some(&store), "skills-sh", "anthropics/skills/pdf").unwrap();
    assert_eq!(shown.entry.installs, Some(241_954));
    assert_eq!(shown.status, ResultStatus::Cached);
    assert_eq!(shown.age, Some(Duration::from_secs(120)));
    let cached =
        catalog::cached_entry(&sx, Some(&store), "skills-sh", "openai/skills/pdf").unwrap();
    assert_eq!(cached.name, "pdf tools");
    assert_eq!(
        http.asked().len(),
        1,
        "show and cached_entry make no request"
    );
}

#[test]
fn install_is_the_github_repository_with_the_skill_picked() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    let env = env_at(&fx, 0);
    let sx = sx(&fx, &env);
    let cx = CatalogEnv {
        sx: &sx,
        http: &http,
    };
    // Not searched first: the id alone is enough.
    for searched in [false, true] {
        if searched {
            search(&fx, &store, 0, &http, "pdf");
        }
        let (request, entry) = catalog::skill_request(
            &cx,
            Some(&store),
            "catalog:skills-sh/anthropics/skills/pdf",
            None,
            None,
        )
        .unwrap();
        match &request.source {
            Source::Git { url, .. } => assert_eq!(url, "https://github.com/anthropics/skills"),
            other => panic!("{other:?}"),
        }
        assert_eq!(request.skill.as_deref(), Some("pdf"));
        assert_eq!(
            request.catalog.as_deref(),
            Some("skills-sh/anthropics/skills/pdf")
        );
        assert_eq!(entry.installs.is_some(), searched);
    }
    let err = catalog::skill_request(&cx, Some(&store), "catalog:skills-sh/../x", None, None)
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotFound);
    assert_eq!(http.asked().len(), 1, "an install asks skills.sh nothing");
}

#[test]
fn an_overlong_id_is_skipped_not_shortened() {
    let fx = Fx::new();
    let store = setup(&fx);
    let long = format!("acme/tools/{}", "a".repeat(220));
    let body = format!(
        r#"{{"skills":[{{"id":"{long}","source":"acme/tools","name":"long"}},
          {{"id":"acme/tools/ok","source":"acme/tools","name":"ok"}},
          {{"id":"acme/tools/bad name","source":"acme/tools","name":"spaced"}}]}}"#
    );
    let http = Fake::new(200, &body);
    let results = search(&fx, &store, 0, &http, "tools");
    let ids: Vec<&str> = results.entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["acme/tools/ok"]);
}

#[test]
fn a_failed_refresh_keeps_the_saved_pages_and_a_good_one_drops_them() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    search(&fx, &store, 0, &http, "pdf");
    let day = 25 * 60 * 60;
    let env = env_at(&fx, day);
    let sx = sx(&fx, &env);
    let cx = CatalogEnv {
        sx: &sx,
        http: &http,
    };

    http.fail();
    let refreshed = catalog::refresh(&cx, Some(&store), Some("skills-sh")).unwrap();
    assert_eq!(refreshed[0].status, ResultStatus::Error);
    let stale = search(&fx, &store, day, &http, "pdf");
    assert_eq!(stale.status, ResultStatus::Stale);
    assert_eq!(
        stale.entries.len(),
        3,
        "the saved page survives a failed refresh"
    );
    let shown = catalog::show(&cx, Some(&store), "skills-sh", "anthropics/skills/pdf").unwrap();
    assert_eq!(shown.status, ResultStatus::Stale, "older than the TTL");
    assert_eq!(shown.entry.installs, Some(241_954));

    http.succeed(ANSWER);
    let refreshed = catalog::refresh(&cx, Some(&store), Some("skills-sh")).unwrap();
    assert_eq!(refreshed[0].status, ResultStatus::Fresh);
    assert!(http.asked().last().unwrap().contains("q=skills"));
    let gone = catalog::show(&cx, Some(&store), "skills-sh", "anthropics/skills/pdf");
    assert_eq!(gone.unwrap_err().code(), ErrorCode::NotFound);
}

#[test]
fn show_while_online_catalogs_are_off_is_labeled_off() {
    let fx = Fx::new();
    let store = setup(&fx);
    let http = Fake::new(200, ANSWER);
    search(&fx, &store, 0, &http, "pdf");
    catalog::set_online(&fx.fs, &fx.home, false, &[]).unwrap();
    let env = env_at(&fx, 60);
    let sx = sx(&fx, &env);
    let cx = CatalogEnv {
        sx: &sx,
        http: &http,
    };
    let shown = catalog::show(&cx, Some(&store), "skills-sh", "openai/skills/pdf").unwrap();
    assert_eq!(shown.status, ResultStatus::Off);
}

#[test]
fn turning_catalogs_on_before_skills_sh_asks_again() {
    let fx = Fx::new();
    let store = fx.store();
    let contacts = catalog::contacts(&catalog::list(Some(&store)).unwrap());
    assert!(contacts.contains(&"skills.sh".to_owned()));

    // A file from before 0.9.0: on, no list of hosts.
    fx.write(
        &fx.home.state_dir().join("local-settings.toml"),
        &format!(
            "schema = {}\nonline_catalogs = true\n",
            agent_loadout_core::model::SCHEMA_VERSION
        ),
    );
    let setting = catalog::online(&fx.fs, &fx.home).unwrap();
    assert!(setting.on && setting.answered);
    assert!(!setting.decided(&contacts), "asked again, naming skills.sh");

    // Agreed with an older list: still asked.
    let older = vec![
        "registry.modelcontextprotocol.io".to_owned(),
        "github.com".to_owned(),
    ];
    catalog::set_online(&fx.fs, &fx.home, true, &older).unwrap();
    assert!(
        !catalog::online(&fx.fs, &fx.home)
            .unwrap()
            .decided(&contacts)
    );

    // Agreed with every host named: not asked.
    catalog::set_online(&fx.fs, &fx.home, true, &contacts).unwrap();
    assert!(
        catalog::online(&fx.fs, &fx.home)
            .unwrap()
            .decided(&contacts)
    );

    // "Not now" stays answered whatever the hosts.
    catalog::set_online(&fx.fs, &fx.home, false, &[]).unwrap();
    assert!(
        catalog::online(&fx.fs, &fx.home)
            .unwrap()
            .decided(&contacts)
    );
}

/// A `local-settings.toml` from before 0.9.0: online catalogs on, no host
/// list.
fn pre_0_9(fx: &Fx) {
    fx.write(
        &fx.home.state_dir().join("local-settings.toml"),
        &format!(
            "schema = {}\nonline_catalogs = true\n",
            agent_loadout_core::model::SCHEMA_VERSION
        ),
    );
}

fn search_in(fx: &Fx, store: &Store<'_>, http: &Fake, catalog: &str) -> catalog::Results {
    let env = env_at(fx, 0);
    let sx = sx(fx, &env);
    let cx = CatalogEnv { sx: &sx, http };
    catalog::search_one(&cx, Some(store), catalog, "pdf tools", None).unwrap()
}

/// #40: the hosts of before 0.9.0 count as approved; only skills.sh is
/// asked about, and it is not contacted meanwhile.
#[test]
fn an_answer_from_before_0_9_asks_only_about_skills_sh() {
    let fx = Fx::new();
    let store = fx.store();
    let contacts = catalog::contacts(&catalog::list(Some(&store)).unwrap());
    pre_0_9(&fx);
    let setting = catalog::online(&fx.fs, &fx.home).unwrap();
    assert_eq!(setting.to_ask(&contacts), ["skills.sh"]);
    assert_eq!(setting.unapproved(&contacts), ["skills.sh"]);
    assert!(setting.allows("registry.modelcontextprotocol.io") && setting.allows("github.com"));
    assert!(!setting.allows("skills.sh"));

    let http = Fake::new(200, ANSWER);
    let waiting = search_in(&fx, &store, &http, "skills-sh");
    assert_eq!(waiting.status, ResultStatus::Off);
    let error = waiting.error.unwrap();
    assert_eq!(error.code(), ErrorCode::CatalogHostWaiting);
    assert!(error.message().contains("skills.sh"), "{error}");
    assert!(http.asked().is_empty(), "skills.sh is not contacted");
    // The registry, approved then, is still searched.
    search_in(&fx, &store, &http, "mcp-registry");
    assert!(
        http.asked()
            .iter()
            .all(|url| url.starts_with("https://registry.modelcontextprotocol.io/")),
        "{:?}",
        http.asked()
    );
    assert!(!http.asked().is_empty());
}

/// #40: Not now is remembered per host (no question, skills.sh unused,
/// the other catalogs searched); Allow approves it later.
#[test]
fn not_now_is_remembered_and_allow_approves_the_host() {
    let fx = Fx::new();
    let store = fx.store();
    let contacts = catalog::contacts(&catalog::list(Some(&store)).unwrap());
    pre_0_9(&fx);
    let skills_sh = ["skills.sh".to_owned()];

    catalog::answer_hosts(&fx.fs, &fx.home, &skills_sh, false).unwrap();
    let setting = catalog::online(&fx.fs, &fx.home).unwrap();
    assert!(setting.decided(&contacts), "not asked again");
    assert!(setting.to_ask(&contacts).is_empty());
    assert_eq!(setting.unapproved(&contacts), skills_sh);
    assert_eq!(setting.not_now, skills_sh);
    let http = Fake::new(200, ANSWER);
    assert_eq!(
        search_in(&fx, &store, &http, "skills-sh").status,
        ResultStatus::Off
    );
    assert!(http.asked().is_empty(), "skills.sh is not contacted");
    search_in(&fx, &store, &http, "mcp-registry");
    assert!(!http.asked().is_empty(), "the registry is searched");

    catalog::answer_hosts(&fx.fs, &fx.home, &skills_sh, true).unwrap();
    let setting = catalog::online(&fx.fs, &fx.home).unwrap();
    assert!(setting.decided(&contacts) && setting.unapproved(&contacts).is_empty());
    assert!(setting.not_now.is_empty());
    let saved = fx.read(&fx.home.state_dir().join("local-settings.toml"));
    for host in [
        "registry.modelcontextprotocol.io",
        "github.com",
        "skills.sh",
    ] {
        assert!(
            saved.contains(host),
            "the legacy hosts are written out: {saved}"
        );
    }
    let http = Fake::new(200, ANSWER);
    let found = search_in(&fx, &store, &http, "skills-sh");
    assert_eq!(found.status, ResultStatus::Fresh, "{:?}", found.error);
    assert!(http.asked().iter().any(|url| url.contains("skills.sh")));

    // Saved pages of a host that waits again (a pre-0.9 file written back):
    // answered from the cache, not contacted, and the reason is kept.
    pre_0_9(&fx);
    let http = Fake::new(200, ANSWER);
    let saved = search_in(&fx, &store, &http, "skills-sh");
    assert_eq!(saved.status, ResultStatus::Off);
    assert!(!saved.entries.is_empty(), "the saved page answers");
    assert_eq!(
        saved.error.map(|err| err.code()),
        Some(ErrorCode::CatalogHostWaiting)
    );
    assert!(http.asked().is_empty());
}

/// Turning catalogs on again approves every host named, a "Not now" one
/// included.
#[test]
fn turning_catalogs_on_again_approves_a_host_answered_not_now() {
    let fx = Fx::new();
    let store = fx.store();
    let contacts = catalog::contacts(&catalog::list(Some(&store)).unwrap());
    pre_0_9(&fx);
    catalog::answer_hosts(&fx.fs, &fx.home, &["skills.sh".to_owned()], false).unwrap();
    catalog::set_online(&fx.fs, &fx.home, true, &contacts).unwrap();
    let setting = catalog::online(&fx.fs, &fx.home).unwrap();
    assert!(setting.allows("skills.sh") && setting.not_now.is_empty());
    assert!(setting.unapproved(&contacts).is_empty());
}
