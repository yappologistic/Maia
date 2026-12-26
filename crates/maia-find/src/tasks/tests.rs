use super::*;
use crate::testing::Tree;

fn names(list: &List) -> Vec<&str> {
    list.0.iter().map(|task| &*task.name).collect()
}

fn told(list: &List) -> Vec<(&str, &str)> {
    list.0
        .iter()
        .map(|task| (&*task.name, &*task.detail))
        .collect()
}

fn commands(tasks: &[Task]) -> Vec<String> {
    tasks.iter().map(|task| task.command.join(" ")).collect()
}

#[test]
fn scripts_run_with_the_package_manager_of_the_project() {
    let tree = Tree::new();
    tree.file(
        "web/package.json",
        r#"{"name":"w","scripts":{"dev":"vite","build":"vite build","test":"vitest run"}}"#,
    );
    tree.file("web/pnpm-lock.yaml", "");
    let groups = detect_in(&tree.path("web"));
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].source, "package.json · pnpm");
    let build = &groups[0].tasks[1];
    assert_eq!((&*build.name, &*build.detail), ("build", "vite build"));
    assert_eq!(
        commands(&groups[0].tasks),
        ["pnpm run dev", "pnpm run build", "pnpm run test"],
        "in the manifest's order"
    );
    for (lock, manager) in [
        ("yarn.lock", "yarn"),
        ("bun.lockb", "bun"),
        ("package-lock.json", "npm"),
    ] {
        tree.file(&format!("{manager}/{lock}"), "");
        assert_eq!(package_manager(&tree.path(manager), "{}"), manager);
    }
    let named = r#"{"packageManager":"yarn@4.1.0"}"#;
    assert_eq!(package_manager(&tree.path("web"), named), "yarn");
    assert_eq!(
        package_manager(tree.root(), r#"{"packageManager":"rm@1"}"#),
        "npm"
    );
}

#[test]
fn a_name_is_never_an_option() {
    let text = r#"{"scripts":{"--prefix=/x":"a","ok":"b","a\nb":"c","":"d","b&calc":"e","%PATH%":"f","ok":"again"}}"#;
    assert_eq!(
        names(&json::scripts(text, "scripts", &["npm", "run"])),
        ["ok"]
    );
    assert_eq!(names(&lines::targets("-f/etc/x fine:\n")), ["fine"]);
    assert_eq!(names(&lines::taskfile("tasks:\n  --init:\n  a:\n")), ["a"]);
    let many: Vec<String> = (0..MOST + 5).map(|n| format!("t{n}:")).collect();
    assert_eq!(lines::targets(&many.join("\n")).0.len(), MOST);
    let long = format!("# {}\nt:\n", "word ".repeat(100_000));
    assert!(lines::targets(&long).0[0].detail.len() < 2 * DETAIL);
}

#[test]
fn cargo_runs_each_program_and_example() {
    let tree = Tree::new();
    let manifest = "[package]\nname = \"app\" # the name\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"helper\"\n\n\
        [dependencies]\nserde = { version = \"1\", features = [\n  \"derive\",\n] }\nname = \"no\"\n";
    for file in [
        "src/main.rs",
        "src/bin/extra.rs",
        "examples/demo.rs",
        "examples/multi/main.rs",
        "examples/x.txt",
    ] {
        tree.file(file, "");
    }
    let tasks = cargo::tasks(tree.root(), manifest);
    let wanted = [
        "build",
        "run app",
        "run helper",
        "run extra",
        "check",
        "test",
        "example demo",
        "example multi",
    ];
    assert_eq!(names(&tasks), wanted);
    assert_eq!(tasks.0[2].command, ["cargo", "run", "--bin", "helper"]);
    assert_eq!(tasks.0[6].command, ["cargo", "run", "--example", "demo"]);
    let one = Tree::new();
    one.file("src/main.rs", "");
    let of = |manifest| cargo::tasks(one.root(), manifest);
    assert_eq!(
        names(&of("[package]\nname = \"x\"\n")),
        ["build", "run", "check", "test"]
    );
    assert_eq!(names(&of("[workspace]\n")), ["build", "check", "test"]);
    assert_eq!(
        names(&of("[workspace.package]\nedition = \"2024\"\n")).len(),
        3
    );
    assert_eq!(names(&of("[dependencies]\n")), [""; 0]);
}

#[test]
fn a_makefile_gives_its_targets() {
    let make = "CC := gcc\nVAR = a:b\n.PHONY: all clean\n# Build it all\nall: app lib\n\tgcc x\n\
        app lib: main.o\n%.o: %.c\n\t$(CC) -c $<\nclean: ## remove output\n\trm -f x\ninstall::\n$(OUT): x\nall: again\n";
    let tasks = lines::targets(make);
    let wanted = [
        ("all", "Build it all"),
        ("app", ""),
        ("lib", ""),
        ("clean", "remove output"),
        ("install", ""),
    ];
    assert_eq!(told(&tasks), wanted);
    assert_eq!(tasks.0[0].command, ["make", "all"]);
}

#[test]
fn a_justfile_gives_its_public_recipes() {
    let just = "set shell := [\"bash\", \"-c\"]\nalias b := build\nversion := \"1\"\n\n# Build everything\nbuild:\n    \
        cargo build\n\ntest filter='a:b':\n    cargo test\n\n_helper:\n    echo\n\n[private]\nhidden:\n    echo\n\n\
        @deploy env +args: build\n    echo {{env}}\n";
    let tasks = lines::recipes(just);
    let wanted = [
        ("build", "Build everything"),
        ("test", "filter='a:b'"),
        ("deploy", "env +args"),
    ];
    assert_eq!(told(&tasks), wanted);
    assert_eq!(tasks.0[0].command, ["just", "build"]);
}

#[test]
fn python_scripts_run_with_their_tool() {
    let tree = Tree::new();
    tree.file(
        "pyproject.toml",
        "[project]\nname = \"p\"\n[project.scripts]\nserve = \"p.app:main\"\n\n[tool.poe.tasks]\n\
         lint = \"ruff # check .\"\nfmt = { cmd = \"ruff format\" }\nlong = \"\"\"\none\ntwo\n\"\"\"\n\"odd one\" = 'x\\y'\n",
    );
    let of = || detect_in(tree.root());
    assert_eq!(
        commands(&of()[0].tasks),
        ["serve"],
        "installed, it is a program"
    );
    tree.file("uv.lock", "");
    let groups = of();
    let sources: Vec<&str> = groups.iter().map(|group| &*group.source).collect();
    assert_eq!(sources, ["pyproject.toml · uv", "pyproject.toml · poe"]);
    assert_eq!(commands(&groups[0].tasks), ["uv run serve"]);
    let poe = List(groups[1].tasks.clone());
    let wanted = [
        ("lint", "ruff # check ."),
        ("fmt", "{ cmd = \"ruff format\" }"),
        ("long", "one two"),
        ("odd one", "x\\y"),
    ];
    assert_eq!(told(&poe), wanted);
}

#[test]
fn deno_go_task_and_composer_give_theirs() {
    let deno = "{\n  // dev \"server\"\n  \"tasks\": { \"start\": \"deno run -A main.ts\", /* x */ \"url\": \"echo \\\"https://x.y\" }\n}";
    let tasks = json::scripts(&json::without_comments(deno), "tasks", &["deno", "task"]);
    assert_eq!(
        told(&tasks),
        [
            ("start", "deno run -A main.ts"),
            ("url", "echo \"https://x.y")
        ]
    );
    let taskfile = "version: '3'\ntasks:\n  build:\n    desc: Build the app\n    cmds:\n      - go build\n  \"lint\":\n    cmds: [golangci-lint run]\nvars:\n  X: y\n";
    assert_eq!(
        told(&lines::taskfile(taskfile)),
        [("build", "Build the app"), ("lint", "")]
    );
    let tree = Tree::new();
    tree.file("go.mod", "module x\n");
    tree.file("main.go", "package main\n");
    tree.file(
        "composer.json",
        "\u{feff}{\"scripts\":{\"test\":\"phpunit\",\"cs\":[\"phpcs\",\"phpstan\"]}}",
    );
    let groups = detect_in(tree.root());
    let sources: Vec<&str> = groups.iter().map(|group| &*group.source).collect();
    assert_eq!(sources, ["composer.json", "go.mod"]);
    assert_eq!(groups[0].tasks[1].detail, "phpcs && phpstan");
    let go = [
        "go build ./...",
        "go run .",
        "go test ./...",
        "go vet ./...",
    ];
    assert_eq!(commands(&groups[1].tasks), go);
}

#[test]
fn the_nearest_manifest_comes_first() {
    let tree = Tree::new();
    tree.folder("above/top/.git");
    tree.folder("above/top/web/src");
    tree.file("above/Makefile", "outside:\n");
    tree.file("above/top/Makefile", "all:\n");
    tree.file(
        "above/top/web/package.json",
        r#"{"scripts":{"dev":"vite"}}"#,
    );
    let groups = detect(&tree.path("above/top/web/src"), Path::new("/home/nobody"));
    let found: Vec<(&Path, &str)> = groups
        .iter()
        .map(|group| (&*group.folder, &*group.source))
        .collect();
    let (web, top) = (tree.path("above/top/web"), tree.path("above/top"));
    assert_eq!(found[0], (&*web, "package.json · npm"));
    // Where a disk makes no difference, it is found by the first spelling that is tried.
    assert!(found[1].0 == top && found[1].1.eq_ignore_ascii_case("Makefile"));
    assert_eq!(found.len(), 2, "not outside");
}
