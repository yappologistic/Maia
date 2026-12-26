//! Answers as GitHub gives them, cut short and about people who don't exist.

pub(super) const WHO_ANSWER: &str = r##"{"data":{"viewer":{"id":"U_example","login":"ana-lima",
"name":"Ana Lima","bio":"Writes small tools\nfor quiet machines.","pronouns":"she/her",
"location":"Porto","company":null,"websiteUrl":"https://ana.example",
"createdAt":"2019-04-12T10:00:00Z","avatarUrl":"https://avatars.githubusercontent.com/u/1?v=4",
"status":{"message":"On a train"},
"followers":{"totalCount":1204,"nodes":[
{"login":"f0","avatarUrl":"https://avatars.githubusercontent.com/u/10?v=4"},
{"login":"f1","avatarUrl":"https://avatars.githubusercontent.com/u/11?v=4"}]},
"following":{"totalCount":12},
"organizations":{"nodes":[
{"login":"tinyco","avatarUrl":"https://avatars.githubusercontent.com/u/99?v=4"}]},
"contributionsCollection":{"contributionCalendar":{"totalContributions":1318,"weeks":[
{"contributionDays":[
{"date":"2025-10-24","contributionCount":0,"contributionLevel":"NONE","weekday":3},
{"date":"2025-10-25","contributionCount":1,"contributionLevel":"FIRST_QUARTILE","weekday":4}]},
{"contributionDays":[
{"date":"2025-10-26","contributionCount":21,"contributionLevel":"FOURTH_QUARTILE","weekday":0},
{"date":"2025-10-27","contributionCount":9,"contributionLevel":"SECOND_QUARTILE","weekday":1}]}]}},
"repositories":{"totalCount":3,"nodes":[
{"nameWithOwner":"ana-lima/lamp","createdAt":"2026-09-14T09:12:00Z",
"url":"https://github.com/ana-lima/lamp",
"languages":{"edges":[{"size":300,"node":{"name":"Rust","color":"#dea584"}},
{"size":50,"node":{"name":"Shell","color":null}}]},
"releases":{"nodes":[{"name":"Lamp 0.1.0","tagName":"v0.1.0","createdAt":"2026-09-30T10:00:00Z",
"url":"https://github.com/ana-lima/lamp/releases/v0.1.0"}]}},
{"nameWithOwner":"ana-lima/notes","createdAt":"2020-05-02T18:40:00Z",
"url":"https://github.com/ana-lima/notes",
"languages":{"edges":[{"size":50,"node":{"name":"Shell","color":null}}]},
"releases":{"nodes":[{"name":"","tagName":"v2","createdAt":"2026-01-30T10:00:00Z",
"url":"https://github.com/ana-lima/notes/releases/v2"}]}}]}}}}"##;

pub(super) const LATELY_ANSWER: &str = r#"{"data":{"viewer":{"repositories":{"nodes":[
{"nameWithOwner":"ana-lima/lamp","defaultBranchRef":{"target":{"history":{"nodes":[
{"oid":"abc0000000000000000000000000000000000000","messageHeadline":"Keep the lamp lit",
"committedDate":"2026-10-12T16:20:05Z",
"url":"https://github.com/ana-lima/lamp/commit/abc0000000000000000000000000000000000000"},
{"oid":"--output=x","messageHeadline":"Strange","committedDate":"2026-02-12T16:02:44Z",
"url":"file:///etc/passwd"},
{"oid":"abc0020000000000000000000000000000000000","messageHeadline":"Undated",
"committedDate":null,"url":null}]}}}},
{"nameWithOwner":"ana-lima/empty","defaultBranchRef":null}]}}}}"#;

pub(super) const BADGES: &str = concat!(
    r#"<a href="/ana-lima?achievement=starstruck"><img src="/assets/starstruck-bronze-b7.png" "#,
    r#"data-hovercard-url="/users/ana-lima/achievements/starstruck/detail?hovercard=1" "#,
    r#"alt="Achievement: Starstruck" class="badge" /><span class="label">x4</span></a>"#,
    r#"<a href="/ana-lima?achievement=quickdraw"><img src="/assets/quickdraw-default-39.png" "#,
    r#"data-hovercard-url="/users/ana-lima/achievements/quickdraw/detail?hovercard=1" "#,
    r#"alt="Achievement: Quickdraw" class="badge" /></a>"#,
    r#"<a href="/ana-lima?achievement=pull-shark"><img src="/assets/pull-shark-gold-a3.png" "#,
    r#"data-hovercard-url="/users/ana-lima/achievements/pull-shark/detail?hovercard=1" "#,
    r#"alt="Achievement: Pull Shark" class="badge" /><span class="label">x2</span></a>"#,
);
