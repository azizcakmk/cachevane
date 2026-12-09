# Security

Cachevane deletes files, so a bug that could delete the wrong thing is treated as a security issue.

## Reporting

Please **do not open a public issue** for:

- anything that could make Cachevane delete files outside what a rule allows,
- a way around the safety checks (`crates/core/src/safety.rs`),
- a rule that deletes personal data (memory, chats, logins, settings) without saying so,
- any network access by Cachevane (it must stay fully offline).

Report it privately through GitHub instead: **Security → Report a vulnerability** on this repository. Include the OS, the command or screen you used and, if possible, the folder layout that triggers it.

You should get an answer within a week. Fixes are released as soon as possible, and you will be credited unless you prefer not to be.

## Wrong but harmless rules

A rule that misses a cache, reports a wrong size or has an outdated path is not a security issue. Open a normal issue with the "New rule" or "Bug" template.
