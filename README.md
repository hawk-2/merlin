# Merlin

Merlin is Hawk²'s Rust adapter for reading Google Classroom through [LMSpec](https://github.com/hawk-2/LMSpec). It runs on your computer, signs in as a student with Google's official OAuth flow, and serves that student's classes to LMSpec clients such as [Kestrel](https://github.com/hawk-2/kestrel). It can't change anything in Classroom.

## Supported methods

| Service | Method | Filters |
|---|---|---|
| ProviderService | GetProviderInfo, GetConnectionInfo, GetCapabilities | |
| AcademicService | GetCurrentUser, GetCourse, ListCourses, GetSection | |
| AcademicService | ListSections | `course` |
| ClassroomService | GetAssignment, GetStudentAssignment, GetSubmission | |
| ClassroomService | ListAssignments | `section`, `topic`, `kinds` |
| ClassroomService | ListStudentAssignments | `student`, `section`, `assignment`, `progress_statuses` |
| ClassroomService | ListSubmissions | `assignment`, `author`, `statuses` |
| ClassroomService | ListTopics, ListAnnouncements | `section` |
| ClassroomService | ListMaterials | `section`, `topic`, `kinds` |
| AssessmentService | GetGrade | |
| AssessmentService | ListGrades | `student`, `assignment`, `section`, `statuses` |

Other methods on these services return `UNIMPLEMENTED`. The file, task, sync and workload services aren't registered. A filter that isn't listed returns `INVALID_ARGUMENT`. The [mapping notes](docs/google-classroom-mapping.md) explain how Google's records become LMSpec ones.

## Run with sample data

Install Rust and the [Buf CLI](https://buf.build/docs/cli/), then run:

```sh
cargo run --locked --bin merlin
```

Merlin listens on `127.0.0.1:50052`. The sample data is made up and needs no login. From a Kestrel clone, connect with:

```sh
KESTREL_ENDPOINT=http://127.0.0.1:50052 cargo run --locked
```

## Connect to Google Classroom

Use personal Google accounts and a test class. School accounts usually won't work, because Google blocks under-18 school accounts from apps the school's admin hasn't approved.

### Set up Google Cloud

1. In [Google Cloud](https://console.cloud.google.com/), create a project and turn on the Google Classroom API.
2. Set up the OAuth consent screen as External and leave it in Testing. Add the student's Google account as a test user.
3. Create an OAuth client of type Desktop app and download its JSON file.
4. Save that file as `~/.merlin/client.json`. Don't put it in a repo.

### Sign in and start

```sh
cargo run --locked --bin merlin-login
```

Sign in as the student and leave every permission ticked. If one is missing, the command names it and saves nothing. The login is saved to `~/.merlin/token.json`, which only your account can read. `--no-open` prints the address without opening a browser, and `--timeout SECONDS` changes the five-minute wait.

Then start Merlin with a separate local credential:

```sh
export MERLIN_GRPC_TOKEN="$(openssl rand -hex 32)"
MERLIN_PROFILE=google cargo run --locked --bin merlin
```

Clients send that credential as `authorization: Bearer <credential>`. For Kestrel, set `CORVUS_GRPC_TOKEN` to the same value. The Google login stays with Merlin.

While the Google project is in Testing, Google ends each login after 7 days. Run `merlin-login` again and restart Merlin.

### Settings

Merlin also reads these from a `.env` file. See [.env.example](.env.example).

| Setting | Default |
|---|---|
| `MERLIN_PROFILE` | `fixture`, or `google` for live data |
| `MERLIN_GRPC_TOKEN` | required for `google`, at least 32 characters |
| `MERLIN_TIMEZONE` | `America/New_York` |
| `MERLIN_CLIENT_FILE` | `~/.merlin/client.json` |
| `MERLIN_TOKEN_FILE` | `~/.merlin/token.json` |
| `RUST_LOG` | `info` |

## Limits

- Only active classes where the signed-in user is a student are read.
- If Google refuses one class, any list that covers it fails with `PERMISSION_DENIED`. LMSpec can't mark a list as incomplete, so Merlin doesn't return a partial one. Filtering by another class still works.
- Attachments are links. Merlin doesn't download files.
- Page tokens stop working when Merlin restarts.

## What has been tested

| Area | How |
|---|---|
| Mapping, filters, paging, credentials and gRPC calls | Automated tests with sample data |
| Kestrel `31441e2`, unmodified | By hand with sample data |
| Google requests, errors, login and token refresh | Automated tests with a mock server |
| A real Google account and class | Not yet |

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## License

[MIT](LICENSE) © 2026 Hawk². The paging, ID, error and router code comes from [Corvus](https://github.com/hawk-2/Corvus), also MIT. Merlin is an independent project and isn't affiliated with Google.
