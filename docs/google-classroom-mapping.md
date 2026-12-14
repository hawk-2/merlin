# Google Classroom mapping

How Merlin turns [Google Classroom API](https://developers.google.com/workspace/classroom/reference/rest) records into LMSpec ones.

## IDs

The provider ID is `google-classroom`. The instance ID is `classroom.google.com`, or `merlin-fixture` for sample data.

| LMSpec resource | Google record | Resource ID |
|---|---|---|
| User | `userProfiles` | `user` |
| Course, Section | `courses` | `class` |
| Assignment | `courses.courseWork` | `class:work` |
| StudentAssignment, Grade | `studentSubmissions` | `class:work:user` |
| Submission | `studentSubmissions` | `class:work:submission` |
| Topic | `courses.topics` | `class:topic` |
| Material | `courses.courseWorkMaterials` | `class:material` |
| Announcement | `courses.announcements` | `class:announcement` |

Google has no split between courses and sections, so each class becomes one of each. The section's code is Google's section name.

## Progress

| Google submission state | Progress | Submission status |
|---|---|---|
| `NEW` | Not started | no submission listed |
| `CREATED` | Unspecified | Draft |
| `TURNED_IN` | Completed | Submitted |
| `RETURNED`, with a turn-in still in effect | Completed | Returned |
| `RETURNED`, otherwise | Unspecified | Returned |
| `RECLAIMED_BY_STUDENT` | In progress | Withdrawn |
| anything else | Unspecified | Unspecified |

A teacher can return work that was never turned in, so `RETURNED` alone doesn't mean it was done. Merlin reads the state history in time order. Turning work in counts until the student takes it back. If any history entry has no time, Merlin doesn't assume a turn-in.

`late` is passed through, including an explicit false. `missing`, `exempt` and `incomplete` are never set, because Google has no such fields.

## Deadlines

Google sends due dates in UTC. A date without a time means 23:59 that day, and an empty time means midnight. An impossible date is left out with a warning in the log.

## Grades

A grade exists only when Google sends `assignedGrade`, which Classroom sets when work is returned. Zero counts as a grade. The maximum is left out when the assignment has none. Draft grades are never read.

## Other details

- An assignment's kind is Other, with Google's `workType` as the provider kind. Google doesn't say whether work is homework or an exam.
- A material with one link is a Link, and one with a single YouTube video is a Video. Other materials have no kind.
- Descriptions and announcements are plain text. Drive files, videos, links, forms, Gems and NotebookLM notebooks become links, and only HTTPS ones are kept.
- Merlin asks for the student's email permission because Google's profile lookup needs an email, photo or roster permission. The email address is never passed to clients.
- A submission is skipped, with a warning in the log, if Google doesn't list its assignment.
