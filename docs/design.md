# Google Classroom adapter for LMSpec: design

Status: approved December 13, 2026. "Merlin" is a placeholder name.

## Why

A teammate asked for an LMSpec adapter for Google Classroom and a page for it in the Antora docs. Corvus already does this for Blackbaud. A second provider shows that LMSpec clients such as Kestrel work with more than one learning platform.

## Goals

- Serve a student's Google Classroom data through LMSpec gRPC.
- Work with Kestrel without changing Kestrel.
- Run a full demo from synthetic data with no login.
- Run a live demo from a test class on personal Google accounts.
- Document setup and limits on the Hawk² docs site.

## Non-goals

- School accounts. Google blocks under-18 school accounts from apps an admin hasn't reviewed.
- Writes of any kind. Google only lets an app turn in work for assignments that the same app created.
- Cookie login, teacher views, rosters, rubrics, file downloads, personal tasks, sync and workload.

## What would make this a failure

- The adapter states something Google didn't say, such as marking work complete when it was only returned.
- Login tokens end up in a repo, a log or a gRPC response.
- The demo depends on a live Google login with no fallback.

## Constraints

- Building starts December 20, 2026 at 12:00 PM ET. Submissions close December 27 at 12:00 PM ET.
- Nothing is published until the project owner approves it.
- The service listens on loopback only.
- LMSpec builds need the Buf CLI.

## Approaches

1. **Separate Rust service (picked).** Reuses Corvus's structure and general-purpose code, and leaves Corvus alone. Some code is duplicated.
2. **Add Google to Corvus.** Keeps one program, but Corvus's data source trait, mappings and provider ID are all Blackbaud-specific, so it needs a refactor first.
3. **Wrap Felix3322/GoogleClassroomAPI.** Quicker to start, but adds Python and its main path logs in with cookies.

## Parts

- **Source:** a trait that returns Google-shaped records. One implementation reads a fixture file, the other calls Google's REST API. Another login method can be added here later.
- **Mapping:** pure functions from Google records to LMSpec messages.
- **Services:** gRPC handlers for identity checks, filters, paging and capability reports.
- **Login:** the `merlin-login` program, which runs Google's desktop OAuth flow and saves a token.

## Behavior

### Login and secrets

- OAuth desktop flow on a random loopback port, with PKCE (S256) and a checked `state` value.
- Scopes, all under `https://www.googleapis.com/auth/`: `classroom.courses.readonly`, `classroom.coursework.me.readonly`, `classroom.courseworkmaterials.readonly`, `classroom.announcements.readonly`, `classroom.topics.readonly`, `classroom.profile.emails`.
- The Google client file is read from `~/.merlin/client.json` and the token is saved to `~/.merlin/token.json`. Both stay outside any repo. The token file has mode 0600.
- While the Google project is in "Testing", Google expires refresh tokens after 7 days. Log in again shortly before recording the demo and before judging.
- Google mode requires a separate local gRPC credential of at least 32 characters.

### Resources

- Google has no split between courses and sections, so each class becomes one Course and one Section with the same ID.
- Google item IDs are only unique within a class, so every item ID is prefixed with its class ID, joined by `:`.
- Only classes where the user is a student are read.
- Due dates are UTC. A due date without a time means 23:59 that day, per Google's reference.

| Google submission state | Progress | Submission status |
|---|---|---|
| `NEW` | Not started | no submission listed |
| `CREATED` | Unspecified | Draft |
| `TURNED_IN` | Completed | Submitted |
| `RETURNED`, with an earlier turn-in | Completed | Returned |
| `RETURNED`, never turned in | Unspecified | Returned |
| `RECLAIMED_BY_STUDENT` | In progress | Withdrawn |

- A grade exists only when Google sends `assignedGrade`. Zero is a real grade.
- `missing`, `exempt` and `incomplete` stay unset because Google has no such fields. `late` is set only when Google says true.
- Attachments become links. The adapter doesn't download files.

### Failures

- If Google refuses some classes, the rest still load. If it refuses all of them, the call returns `PERMISSION_DENIED`.
- An expired or revoked login returns `UNAUTHENTICATED` and the log says to run `merlin-login`.

## Testing

Automated tests use the fixture and a mock HTTP server. One manual check runs against the demo class with Kestrel.

## Left to the builder

Internal helper names, log wording, and how fixture records are worded, provided they're clearly synthetic.
