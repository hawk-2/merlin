# Google Classroom adapter for LMSpec: design

Status: approved December 13, 2026, and revised the same day after a design review. "Merlin" is a placeholder name.

## Why

A teammate asked for an LMSpec adapter for Google Classroom and a page for it in the Antora docs. Corvus already does this for Blackbaud. A second provider shows that LMSpec clients such as Kestrel work with more than one learning platform.

## Goals

- Serve a student's Google Classroom data through LMSpec gRPC.
- Work with Kestrel without changing Kestrel.
- Run a full demo from synthetic data with no login.
- Run a live demo from a test class on personal Google accounts.
- Document setup and limits on the Hawk² docs site.

## Non-goals

- Managed school accounts. Access depends on the school's admin, and Google blocks under-18 accounts from unreviewed apps by default.
- Writes. Read-only is a scope choice for this version. One reason is that Google only lets an app turn in work for assignments that the same app created.
- Cookie login, teacher views, rosters, rubrics, file downloads, personal tasks, sync and workload.

## What would make this a failure

- The adapter states something Google didn't say, such as marking work complete when it was only returned.
- A list is missing work and nothing tells the user.
- Login tokens end up in a repo, a log or a gRPC response.
- The demo depends on a live Google login with no fallback.

## Constraints

- This library is finished before the hackathon. The project's frontend is built during it, from December 20, 2026 at 12:00 PM ET to December 27 at 12:00 PM ET.
- ForgeHacks rules require the submission to say what was added during the event, so this library is listed as earlier work.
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
- `classroom.profile.emails` is there because Google's profile lookup needs an email, photo or roster scope, and that lookup is how the adapter learns who the student is. The adapter never returns the email address.
- The Google client file is read from `~/.merlin/client.json` and the token is saved to `~/.merlin/token.json`. Both stay outside any repo. The token file has mode 0600.
- While the Google project is in "Testing", Google expires refresh tokens after 7 days. Log in again shortly before recording the demo and before judging.
- Google mode requires a separate local gRPC credential of at least 32 characters, generated with `openssl rand -hex 32`. The configured profile decides whether a credential is required.

### Resources

- Google has no split between courses and sections, so each class becomes one Course and one Section with the same ID.
- Google item IDs are only unique within a class, so every item ID is prefixed with its class ID, joined by `:`. A Google ID that is empty or contains `:` is an invalid response.
- Incoming references are checked for provider, instance, kind and the right number of ID parts.
- Only active classes where the user is a student are read.
- Due dates are UTC. A due date without a time means 23:59 that day, per Google's reference. An empty time object means midnight. An impossible date or time leaves the deadline unset and logs a warning. It is never adjusted to a nearby date.

| Google submission state | Progress | Submission status |
|---|---|---|
| `NEW` | Not started | no submission listed |
| `CREATED` | Unspecified | Draft |
| `TURNED_IN` | Completed | Submitted |
| `RETURNED`, with a turn-in still in effect | Completed | Returned |
| `RETURNED`, otherwise | Unspecified | Returned |
| `RECLAIMED_BY_STUDENT` | In progress | Withdrawn |
| anything else | Unspecified | Unspecified |

Whether a turn-in is still in effect comes from the state history, read in timestamp order. `TURNED_IN` puts one in effect and `RECLAIMED_BY_STUDENT` cancels it. If the history is missing or has an entry without a timestamp, no turn-in is assumed. An assignment with no submission record gets no student assignment.

- A grade exists only when Google sends `assignedGrade`, which Classroom sets when work is returned. It is reported as published. Zero is a real grade, and an unknown maximum stays unset. Draft grades are never exposed.
- `missing`, `exempt` and `incomplete` stay unset because Google has no such fields. `late` keeps an explicit true or false and is otherwise unset.
- Attachments become links. The adapter doesn't download files.

### Failures

- If Google refuses any class, the whole list call fails with `PERMISSION_DENIED`, because LMSpec can't mark a list as incomplete. The log names the class ID. In Kestrel this means an error at startup, or the previous data plus an error on refresh.
- A student with no active classes gets an empty list.
- Errors carry a category and a fixed message, never Google's response body.
- An expired or revoked login returns `UNAUTHENTICATED` and the log says to run `merlin-login`.

### Paging

- All of Google's pages are read before filtering. Repeated items are dropped, and results are sorted by ID, so fetch order doesn't affect pages.
- A page cursor only works for the same sign-in, method and filters, and stops working when the service restarts.
- Lists aren't snapshots. Data that changes between pages can shift results.

## Testing

Automated tests use the fixture, a mock HTTP server, and gRPC calls over a real loopback connection. Unchanged Kestrel is checked by hand against the fixture and the demo class. The docs say which behavior was tested with the fixture, with mocks, and live.

## Left to the builder

Internal helper names, log wording, and how fixture records are worded, provided they're clearly synthetic.
