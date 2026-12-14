# Google Classroom Adapter Implementation Plan

**Goal:** Build Merlin, a read-only Rust service that exposes a student's Google Classroom data through LMSpec gRPC, and document it.

**Architecture:** A `Source` trait returns Google-shaped records from either a fixture or Google's REST API. Pure mapping functions turn those into LMSpec messages, and Tonic services handle identity, filters and paging. A second binary runs the OAuth login.

**Tech Stack:** Rust 2024, tonic 0.14, prost 0.14, reqwest 0.12, tokio, wiremock, LMSpec, Antora.

**Spec:** [design.md](design.md)

## Global Constraints

- Finish Tasks 1 to 7 before December 20, 2026, 12:00 PM ET. Tag the last commit before then `pre-hackathon`, so later work is easy to tell apart.
- Don't publish the repo, push, or open a PR without the project owner's approval. Local commits are fine.
- Code lives in `ForgeHacks/merlin`. The docs repo is cloned to `ForgeHacks/hawk-docs`. Paths in Tasks 1 to 6 are relative to `merlin`.
- Provider ID `google-classroom`. Instance ID `classroom.google.com`, or `merlin-fixture` for the fixture.
- The server listens on `127.0.0.1:50052`, so Corvus can keep 50051.
- Secrets never appear in logs, errors, gRPC responses or git.
- Fixture records are synthetic and use `example.invalid` addresses.
- Files marked "port" come from [Corvus](https://github.com/hawk-2/Corvus) at commit `2c13a16` (MIT). Keep its license notice in `LICENSE`.
- Before each commit: `cargo fmt --all -- --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked`.

## Review Focus

1. Work returned with no turn-in, or after the student took it back, must not show as completed. (Task 2)
2. A due time of exactly midnight UTC arrives as an empty `dueTime` object and must not become 23:59. (Task 2)
3. The same item ID in two classes must give two separate resources. (Task 3)
4. One class refusing access must give an error, never a list that is quietly missing work. (Task 4)
5. A user who unticks a permission on Google's consent screen must be told which one is missing, with no token saved. (Task 5)

## File Structure

| File | Responsibility |
|---|---|
| `src/identity.rs`, `src/error.rs`, `src/pagination.rs` | Ported helpers for IDs, errors and paging |
| `src/config.rs`, `src/adapter.rs` | Profile settings and shared state |
| `src/google/models.rs` | Serde types for Google's JSON |
| `src/google/source.rs` | `Source` trait and `FixtureSource` |
| `src/google/client.rs` | `GoogleSource`, the REST implementation |
| `src/google/auth.rs` | Scopes, token file, refresh, login flow |
| `src/mapping/{academic,classroom,assessment,time}.rs` | Google records to LMSpec messages |
| `src/services/{mod,provider,academic,classroom,assessment}.rs` | gRPC handlers and router |
| `src/bin/{merlin,merlin_login}.rs` | Programs |
| `fixtures/classroom.json` | Synthetic demo data |

---

### Task 1: Project, Google types and fixture source

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `LICENSE`, `.env.example`, `.github/workflows/ci.yml`, `src/lib.rs`, `src/config.rs`, `src/adapter.rs`, `src/google/{mod,models,source}.rs`, `fixtures/classroom.json`
- Port: `src/identity.rs`, `src/error.rs`, `src/pagination.rs`
- Test: `tests/common/mod.rs`, `tests/source.rs`, `tests/identity.rs` (port)

**Interfaces:**
- Produces:

```rust
#[tonic::async_trait]
pub trait Source: Send + Sync {
    async fn current_user(&self) -> Result<UserProfile>;
    async fn courses(&self) -> Result<Vec<Course>>;
    async fn course_work(&self, course_id: &str) -> Result<Vec<CourseWork>>;
    async fn submissions(&self, course_id: &str) -> Result<Vec<StudentSubmission>>;
    async fn topics(&self, course_id: &str) -> Result<Vec<Topic>>;
    async fn materials(&self, course_id: &str) -> Result<Vec<CourseWorkMaterial>>;
    async fn announcements(&self, course_id: &str) -> Result<Vec<Announcement>>;
    fn fixture(&self) -> bool { false }
}
impl FixtureSource { pub fn from_json(json: &str) -> Result<Self>; }
pub enum Profile { Fixture, Google }
impl Config { pub fn fixture() -> Self; pub fn google(timezone: &str) -> Result<Self>; }
impl Adapter { pub fn new(config: Config, source: Arc<dyn Source>) -> Result<Self>; }
pub fn scoped(course_id: &str, item_id: &str) -> String; // identity.rs, "course:item"
```

- `Config` has `profile: Profile`, `instance_id: String` and `timezone: Tz`. `Adapter::new` fails if the source's `fixture()` disagrees with the profile. `Adapter` has the same public fields as Corvus's, with `source` in place of `upstream`.
- `tests/common/mod.rs` provides `pub fn adapter() -> Adapter`, built on the fixture.

- [ ] **Step 1: Set up the project.** In this repo, copy Corvus's dependency list, CI workflow and `.gitignore`. Drop the `cookies` feature and `ammonia`. Package name `lmspec-merlin`, library `merlin`. Add `client.json` and `token.json` to `.gitignore`. Install Buf with `brew install bufbuild/buf/buf` and check `buf --version`.

- [ ] **Step 2: Write the fixture.** Use Google's JSON field names, with top-level keys `user`, `courses`, `courseWork`, `submissions`, `topics`, `materials` and `announcements`. It needs:
  - user `900`, "Sample Student"
  - courses `101` "Sample Biology" (section "Period 2", room "301") and `102` "Sample History"
  - one course work item per row of the spec's state table, with ID `1` used in both courses
  - graded work of 0 out of 10, 9.5 out of 10, and 5 with no maximum
  - a question, a topic, a material with one link, and an announcement

- [ ] **Step 3: Write the failing test** in `tests/source.rs`:

```rust
#[tokio::test]
async fn fixture_scopes_records_to_their_course() {
    let source = FixtureSource::from_json(include_str!("../fixtures/classroom.json")).unwrap();
    assert_eq!(source.courses().await.unwrap().len(), 2);
    for course in ["101", "102"] {
        let work = source.course_work(course).await.unwrap();
        assert!(work.iter().any(|w| w.id == "1"));
        assert!(work.iter().all(|w| w.course_id == course));
    }
    assert!(source.course_work("999").await.unwrap().is_empty());
}
```

  Also port Corvus's `tests/identity.rs` and add:
  - `rejects_ids_that_break_the_format`: fixture JSON with an empty ID, or an ID of `1:2`, returns an error.
  - `rejects_references_with_the_wrong_shape`: an assignment reference of `101` or `101:1:2`, and a wrong provider, instance or kind, each give `Error::InvalidRequest`.

- [ ] **Step 4: Run** `cargo test --test source --test identity`. Expected: FAIL to compile.

- [ ] **Step 5: Implement.** Model structs use `#[serde(rename_all = "camelCase")]`. IDs are `String`. Every field Google can omit is an `Option` or a defaulted `Vec`. States and types stay `Option<String>`, so a new Google value can't break parsing. `TimeOfDay` fields default to 0. In `identity.rs`, change `PROVIDER_ID` and replace `composite` with `scoped`. Every Google ID field uses one `deserialize_with` function that rejects an empty ID or one containing `:`. `Identity::validate` also checks the number of ID parts: one for user, course and section; two for assignment, topic, material and announcement; three for student assignment, submission and grade.

- [ ] **Step 6: Run** `cargo test`. Expected: PASS. Commit `feat: add project, Google models and fixture source`.

### Task 2: Mapping

**Files:**
- Create: `src/mapping/{mod,time,academic,classroom,assessment}.rs`
- Test: `tests/mapping.rs`

**Interfaces:**
- Consumes: Task 1 models, `Identity`, `scoped`.
- Produces:

```rust
pub fn timestamp(value: Option<&str>) -> Option<Timestamp>;                          // time
pub fn due(date: Option<&Date>, time: Option<&TimeOfDay>) -> Option<Timestamp>;      // time
pub fn user(id: &Identity, row: &UserProfile) -> User;                               // academic
pub fn course(id: &Identity, row: &google::Course) -> Result<Course>;
pub fn section(id: &Identity, row: &google::Course) -> Result<Section>;
pub fn assignment(id: &Identity, row: &CourseWork) -> Result<Assignment>;            // classroom
pub fn student_assignment(id: &Identity, work: &CourseWork, row: &StudentSubmission) -> StudentAssignment;
pub fn submission(id: &Identity, row: &StudentSubmission) -> Option<Submission>;
pub fn topic(id: &Identity, row: &google::Topic) -> Result<Topic>;
pub fn material(id: &Identity, row: &CourseWorkMaterial) -> Material;
pub fn announcement(id: &Identity, row: &google::Announcement) -> Announcement;
pub fn grade(id: &Identity, work: &CourseWork, row: &StudentSubmission) -> Option<Grade>; // assessment
```

- [ ] **Step 1: Write the failing tests.** `sub(state, history)` is a test helper that builds a submission whose history entries are one minute apart, in the order given.

```rust
#[test]
fn due_dates_are_utc_instants() {
    let date = Date { year: 2026, month: 12, day: 22 };
    let at = |time: Option<TimeOfDay>| due(Some(&date), time.as_ref()).unwrap().seconds;
    assert_eq!(at(Some(TimeOfDay::default())), 1_797_897_600);             // 00:00 UTC
    assert_eq!(at(None), 1_797_897_600 + 23 * 3600 + 59 * 60);             // 23:59 UTC
    assert!(due(None, None).is_none());
    assert!(due(Some(&Date { year: 2026, month: 2, day: 30 }), None).is_none());
    assert!(due(Some(&date), Some(&TimeOfDay { hours: 24, ..Default::default() })).is_none());
}

#[test]
fn progress_follows_the_state_table() {
    use ProgressStatus::*;
    for (state, history, expected) in [
        ("NEW", vec![], NotStarted),
        ("CREATED", vec!["CREATED"], Unspecified),
        ("TURNED_IN", vec!["CREATED", "TURNED_IN"], Completed),
        ("RETURNED", vec!["CREATED", "TURNED_IN", "RETURNED"], Completed),
        ("RETURNED", vec!["CREATED", "RETURNED"], Unspecified),
        ("RETURNED", vec!["TURNED_IN", "RECLAIMED_BY_STUDENT", "RETURNED"], Unspecified),
        ("RETURNED", vec!["TURNED_IN", "RECLAIMED_BY_STUDENT", "TURNED_IN", "RETURNED"], Completed),
        ("RETURNED", vec!["TURNED_IN", "STUDENT_EDITED_AFTER_TURN_IN", "RETURNED"], Completed),
        ("RETURNED", vec![], Unspecified),
        ("RECLAIMED_BY_STUDENT", vec!["TURNED_IN", "RECLAIMED_BY_STUDENT"], InProgress),
        ("SOMETHING_NEW", vec![], Unspecified),
    ] {
        let item = student_assignment(&identity(), &work(), &sub(state, &history));
        assert_eq!(item.progress(), expected, "{state} {history:?}");
        assert_eq!((item.missing, item.exempt, item.incomplete), (None, None, None));
    }
}

#[test]
fn zero_is_a_grade_and_absent_is_not() {
    let mut row = sub("RETURNED", &["TURNED_IN", "RETURNED"]);
    assert!(grade(&identity(), &work(), &row).is_none());
    row.assigned_grade = Some(0.0);
    let grade = grade(&identity(), &work(), &row).unwrap();
    assert_eq!(grade.status(), GradeStatus::Published);
    assert_eq!(
        grade.value.unwrap().value,
        Some(Value::Points(PointsGrade { earned: 0.0, maximum: Some(10.0) }))
    );
}
```

  Also add:
  - `submission_status_follows_the_state_table`: the spec's last column. `NEW` returns `None`.
  - `history_is_read_in_time_order`: reversing the entries of a turn-in, take-back, return history still gives `Unspecified`. Removing one entry's timestamp from a turn-in, return history does too.
  - `late_keeps_false_and_absent_apart`: `Some(false)`, `Some(true)` and `None` all pass through unchanged.
  - `grades_keep_fractions_and_unknown_maximums`: 9.5 stays 9.5, and work without `maxPoints` gives `maximum: None`.
  - `a_grade_stays_published_after_a_take_back`: `RECLAIMED_BY_STUDENT` with `assigned_grade` gives `Published`.
  - `email_is_never_exposed`: `user` leaves `email` unset when Google sends one.
  - `only_https_attachments_become_links`: an `http:` link and a `javascript:` link both produce no block.

- [ ] **Step 2: Run** `cargo test --test mapping`. Expected: FAIL, functions not found.

- [ ] **Step 3: Implement**, using these values:
  - **IDs:** course and section use the class ID. Assignment, topic, material and announcement use `scoped(course, item)`. Student assignment and grade use `course:work:user`. Submission uses `course:work:submission`.
  - **Section:** `title` is the class name, `code` is Google's `section`, `room` is `room`, and `archived` is true only for `ARCHIVED`.
  - **Assignment:** `provider_kind` is Google's `workType`. `kind` is `Other` when that is present, because Google doesn't say homework or exam. `publication` is `Published` only for `PUBLISHED`. `maximum_points` comes from `maxPoints`.
  - **Text:** descriptions and announcement text use `TextFormat::Plain`.
  - **Attachments:** `driveFile.driveFile`, `youtubeVideo`, `link` and `form` become `LinkContent`.
  - **Material kind:** a single link is `Link`, a single YouTube video is `Video`, anything else is `Unspecified`.
  - **Turn-in in effect:** one helper, `effective_turn_in(&StudentSubmission) -> Option<Timestamp>`, sorts the state history by timestamp. `TURNED_IN` sets the value, `RECLAIMED_BY_STUDENT` clears it, and other states leave it alone. It returns `None` if any entry has no timestamp.
  - **Times:** `submitted_at` and `returned_at` are the latest matching history entries. `completed_at` is the turn-in in effect, and only when progress is Completed.
  - **Grade status:** always `Published`, because a grade is only built from `assignedGrade`.
  - **Invalid due dates:** leave the deadline unset and log a warning with the assignment ID.
  - An empty class, assignment or topic title is `Error::InvalidResponse`.

- [ ] **Step 4: Run** `cargo test`. Expected: PASS. Commit `feat: map Classroom records to LMSpec`.

### Task 3: gRPC services and fixture server

**Files:**
- Create: `src/services/{mod,provider,academic,classroom,assessment}.rs`, `src/bin/merlin.rs`
- Test: `tests/services.rs`

**Interfaces:**
- Consumes: Task 1 `Adapter` and `Source`, Task 2 mapping functions.
- Produces: `router(Adapter) -> anyhow::Result<Router>` for fixtures only, and `authenticated_router(Adapter, SecretString) -> anyhow::Result<Router>`, as in Corvus.

| Service | Supported methods | Filters |
|---|---|---|
| Provider | all three | |
| Academic | GetCurrentUser, GetCourse, ListCourses, GetSection, ListSections | ListSections: `course` |
| Classroom | GetAssignment, ListAssignments, GetStudentAssignment, ListStudentAssignments, GetSubmission, ListSubmissions, ListTopics, ListMaterials, ListAnnouncements | Assignments: `section`, `topic`, `kinds`. Student assignments: `student`, `section`, `assignment`, `progress_statuses`. Submissions: `assignment`, `author`, `statuses`. Topics: `section`. Materials: `section`, `topic`, `kinds`. Announcements: `section` |
| Assessment | GetGrade, ListGrades | `student`, `assignment`, `section`, `statuses` |

Other methods on these four services return `UNIMPLEMENTED` and are reported as `Unsupported`. File, Task, Sync and Workload services aren't registered.

- [ ] **Step 1: Write the failing tests** in `tests/services.rs`, calling the service structs directly as Corvus's `tests/integration.rs` does:
  - `identifies_the_provider`: provider ID is `google-classroom`, adapter name is `Merlin`.
  - `capabilities_match_the_table`: the set of methods with support other than `Unsupported` equals the table. No `TaskService` method appears.
  - `same_item_id_in_two_courses_stays_separate`: `ListAssignments` contains resource IDs `101:1` and `102:1`.
  - `kestrel_can_join_progress_to_assignments`: every student assignment's `assignment` ref appears in `ListAssignments`, and its `student` equals `GetCurrentUser`.
  - `rejects_filters_it_cannot_honor`: `missing: Some(true)` on student assignments and `publication_statuses` on assignments both return `InvalidArgument`.
  - `pages_without_gaps_or_repeats`: page size 2 visits every assignment once.
  - `fetch_order_does_not_change_pages`: a test source that answers class 101 slower than 102, then the reverse, gives identical pages.
  - `cursors_only_work_where_they_were_issued`: a cursor reused with another filter, another method or another `Adapter` returns `InvalidArgument`.
  - `no_classes_is_an_empty_list`: every list method returns an empty page.
  - `round_trips_over_a_real_connection`: starts the router on `127.0.0.1:0` and reads every supported list through generated clients, as Corvus's `tests/network.rs` does.
  - `writes_are_unimplemented`: `UpdateStudentProgress` returns `Unimplemented`.
  - `the_google_profile_needs_a_credential`: `router` fails when the profile is `Google`, `Adapter::new` fails when the fixture source is used with the `Google` profile, and `authenticated_router` rejects a 31-character token.

- [ ] **Step 2: Run** `cargo test --test services`. Expected: FAIL to compile.

- [ ] **Step 3: Implement.** Port Corvus's `services/mod.rs` helpers and router. Put the fan-out in one helper on `Adapter`, which Task 4 extends:

```rust
pub async fn each_course<T, F, Fut>(&self, fetch: F) -> Result<Vec<T>>
where F: Fn(Arc<dyn Source>, String) -> Fut, Fut: Future<Output = Result<Vec<T>>>;
```

  It runs up to 8 classes at once with `futures::stream::buffer_unordered`. Support is `Full` for provider methods and `Partial` for the rest, with the limitation text "Active classes where the signed-in user is a student. Read only." or "Synthetic fixture data only".

- [ ] **Step 4: Write `src/bin/merlin.rs`.** `MERLIN_PROFILE` is `fixture` (default) or `google`. Until Task 4, `google` exits with "The google profile is not available yet".

- [ ] **Step 5: Run** `cargo test`. Expected: PASS.

- [ ] **Step 6: Check with Kestrel.** Run `cargo run --locked --bin merlin`, and in a second terminal `KESTREL_ENDPOINT=http://127.0.0.1:50052 cargo run --locked` from a Kestrel clone. Use an unmodified Kestrel and record its commit. Expected: assignments show class names, deadlines and progress, and no task tab or progress keys appear. Commit `feat: serve fixture data over LMSpec`.

### Task 4: Google REST source

**Files:**
- Create: `src/google/client.rs`
- Modify: `src/adapter.rs`, `src/bin/merlin.rs`
- Test: `tests/client.rs`

**Interfaces:**
- Consumes: `Source`, `each_course`.
- Produces:

```rust
#[tonic::async_trait]
pub trait AccessToken: Send + Sync { async fn bearer(&self) -> Result<SecretString>; }
impl GoogleSource { pub fn new(base: Url, token: Arc<dyn AccessToken>) -> Result<Self>; }
```

Requests, relative to `https://classroom.googleapis.com/`:

| Method | Request | List field |
|---|---|---|
| `current_user` | `v1/userProfiles/me` | |
| `courses` | `v1/courses?studentId=me&courseStates=ACTIVE` | `courses` |
| `course_work` | `v1/courses/{id}/courseWork` | `courseWork` |
| `submissions` | `v1/courses/{id}/courseWork/-/studentSubmissions?userId=me` | `studentSubmissions` |
| `topics` | `v1/courses/{id}/topics` | `topic` |
| `materials` | `v1/courses/{id}/courseWorkMaterials` | `courseWorkMaterial` |
| `announcements` | `v1/courses/{id}/announcements` | `announcements` |

- [ ] **Step 1: Write the failing tests** with wiremock:
  - `follows_page_tokens_to_the_end`: two pages of `courseWork` return both items, and the second request carries `pageToken=next`.
  - `stops_on_a_repeated_page_token`: returns `Error::InvalidResponse`.
  - `an_empty_list_is_not_an_error`: a `{}` body gives an empty `Vec`.
  - `maps_http_status`: 401 to `Unauthenticated`, 403 to `PermissionDenied`, 404 to `NotFound`, 429 to `RateLimited`, 503 to `Unavailable`.
  - `repeated_items_across_pages_appear_once`: the same item on both pages is returned once.
  - `one_refused_course_fails_the_list`: course 101 returns 403 and 102 returns one item. `ListAssignments` returns `PermissionDenied`.
  - `all_courses_refused_is_permission_denied`.
  - `errors_are_sanitized`: neither the bearer value nor a marker string in Google's response body appears in the `Debug` or `Display` text of any error above, or in the gRPC status.

- [ ] **Step 2: Run** `cargo test --test client`. Expected: FAIL to compile.

- [ ] **Step 3: Implement.** Use a 10 second request timeout and no redirects. Drop repeated items by ID, keeping the first. In `each_course`, any class error fails the whole call. Wait for all classes, log each failing class ID, and return the error of the lowest class ID so the result doesn't depend on timing.

- [ ] **Step 4: Run** `cargo test`. Expected: PASS. Commit `feat: read live data from Google Classroom`.

### Task 5: Login and token refresh

**Files:**
- Create: `src/google/auth.rs`, `src/bin/merlin_login.rs`
- Modify: `src/bin/merlin.rs`, `.env.example`
- Test: `tests/auth.rs`

**Interfaces:**
- Consumes: `AccessToken`.
- Produces:

```rust
pub const SCOPES: [&str; 6];                                   // the spec's six, as full URLs
pub struct ClientConfig { pub client_id: String, pub client_secret: Option<SecretString> }
impl ClientConfig { pub fn load(path: &Path) -> Result<Self>; } // Google's "installed" JSON
pub struct StoredToken { /* refresh token and granted scopes */ }
impl StoredToken { pub fn load(path: &Path) -> Result<Self>; pub fn save(&self, path: &Path) -> Result<()>; }
pub fn authorization_url(client: &ClientConfig, redirect: &Url, state: &str, challenge: &str) -> Url;
pub fn callback_code(request_target: &str, state: &str) -> Result<String>;
pub async fn exchange(http: &Client, endpoint: &Url, client: &ClientConfig, code: &str, verifier: &str, redirect: &Url) -> Result<StoredToken>;
pub struct RefreshingToken;                                    // implements AccessToken
impl RefreshingToken { pub fn new(endpoint: Url, client: ClientConfig, token: StoredToken) -> Self; }
```

- [ ] **Step 1: Write the failing tests:**
  - `authorization_url_requests_offline_read_only_access`: contains `access_type=offline`, `prompt=consent`, `code_challenge_method=S256` and exactly the six scopes.
  - `callback_rejects_a_wrong_state` and `callback_reports_a_denied_login` (`error=access_denied`).
  - `exchange_names_a_declined_permission`: the response's `scope` omits announcements. The error contains `classroom.announcements.readonly`.
  - `token_file_is_private`: mode is `0o600` after `save`, including when a file with mode `0o644` was already there.
  - `refreshes_once_for_concurrent_calls`: 8 parallel `bearer()` calls make one HTTP request.
  - `revoked_login_is_unauthenticated`: a 400 response with `invalid_grant` gives `Error::Unauthenticated`.
  - `debug_output_hides_secrets` for `ClientConfig` and `StoredToken`.

- [ ] **Step 2: Run** `cargo test --test auth`. Expected: FAIL to compile.

- [ ] **Step 3: Implement.** Authorize at `https://accounts.google.com/o/oauth2/v2/auth` and exchange at `https://oauth2.googleapis.com/token`. Write the token to a new 0600 file in the same folder, then rename it over the old one. Refresh 60 seconds before expiry, behind a `tokio::sync::Mutex`. On `invalid_grant`, log "Google login expired. Run merlin-login."

- [ ] **Step 4: Write `merlin-login`.** It binds `127.0.0.1:0`, opens the browser, waits 5 minutes, accepts one callback, and saves only after the scope check passes. Support `--no-open` and `--timeout SECONDS`. Port the browser opening code from Corvus's `hunter_login.rs`.

- [ ] **Step 5: Connect the `google` profile.** Settings: `MERLIN_CLIENT_FILE` (default `~/.merlin/client.json`), `MERLIN_TOKEN_FILE` (default `~/.merlin/token.json`), `MERLIN_TIMEZONE` (default `America/New_York`) and the required `MERLIN_GRPC_TOKEN`.

- [ ] **Step 6: Run** `cargo test`. Expected: PASS. Commit `feat: add Google login and token refresh`.

### Task 6: Live check and README

**Files:**
- Create: `README.md`, `docs/google-classroom-mapping.md`

**Interfaces:** Consumes the finished programs.

- [ ] **Step 1: Set up Google.** Check early that the teacher account can create a class and the student account can join it, since not every account can. Create the Google Cloud project, turn on the Classroom API, set the consent screen to External and Testing, add the test student as a test user, create a Desktop client, and save its JSON to `~/.merlin/client.json`. The teacher account then needs a class holding: one assignment due later, one turned in, one returned with a grade, one question, one topic, one material and one announcement.

- [ ] **Step 2: Log in and run.** Sign in as the test student in the browser.

```bash
cargo run --locked --bin merlin-login
export MERLIN_GRPC_TOKEN="$(openssl rand -hex 32)"
MERLIN_PROFILE=google cargo run --locked --bin merlin
```

- [ ] **Step 3: Compare with Classroom.** Open Kestrel with `KESTREL_ENDPOINT=http://127.0.0.1:50052` and `CORVUS_GRPC_TOKEN` set to the same value. Check titles, class names, due times in Eastern time, and progress for every item against the Classroom site. Use grpcurl for `ListGrades`, `ListMaterials`, `ListTopics` and `ListAnnouncements`. Add a regression test for each mismatch before fixing it.

- [ ] **Step 4: Write the README and mapping notes.** Build the supported-methods table from the running service's `GetCapabilities` output. Cover both profiles, Google setup, settings, limits, the 7-day login expiry and the MIT credit to Corvus. For each area, state whether it was tested with the fixture, with mocks, or live.

- [ ] **Step 5: Check for secrets.** Install gitleaks, then run `gitleaks git .` for the history and `gitleaks dir .` for staged and untracked files. Expected: no leaks found. Also run `git log -p -- . ':!docs/build-plan.md' | grep -nE 'ya29\.|GOCSPX-|1//0'`. Expected: no output. Commit `docs: describe Merlin setup and limits`.

### Task 7: Antora docs

**Files** (in `hawk-docs`, on a branch named `merlin`):
- Create: `content/modules/ROOT/pages/merlin.adoc`
- Modify: `content/modules/ROOT/nav.adoc`, and `index.adoc`, `lmspec.adoc`, `kestrel.adoc`, `talon.adoc` in `content/modules/ROOT/pages/`

**Interfaces:** Consumes the final commands and settings from Task 6.

- [ ] **Step 1: Write `merlin.adoc`** in the same order as `corvus.adoc`: what it does, supported operations (copied from Task 6's table), run the fixture service, connect Google Classroom (anchor `google-session`), limits. The limits section must cover school accounts being blocked until an admin approves the app, read-only access, and the 7-day expiry.

- [ ] **Step 2: Update the other pages.**
  - `nav.adoc`: `* xref:merlin.adoc[Merlin]` after Corvus.
  - `index.adoc`: a Merlin row, "The Google Classroom adapter that exposes supported resources through LMSpec."
  - `lmspec.adoc` and `talon.adoc`: name Merlin beside Corvus as an adapter.
  - `kestrel.adoc`: a "Connect to Google Classroom through Merlin" section with the two environment variables, noting that `CORVUS_GRPC_TOKEN` carries Merlin's credential.

- [ ] **Step 3: Run** `npm ci && npm run build`. Expected: exit code 0 with no warnings, since the playbook fails on warnings. Open `build/site/index.html` and follow every Merlin link. The GitHub link won't work until the repo is published.

- [ ] **Step 4: Commit** `docs: add Merlin guide`. Get the project owner's approval before publishing either repo.
