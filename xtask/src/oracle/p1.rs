use std::{
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Instant,
};

use rage::{
    cache::{self, Cache},
    crypto::NgKeys,
    rpf::{self, Archive, ChangeSet, EntryKind, NewEntry, Storage, WriteOptions},
};

use super::{Archives, Config, LogicalComparator, RpfComparator, compare_archives, fixture};

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn real_archives() {
    let Some(game) = env::var_os("RUST_GAME").map(PathBuf::from) else {
        println!("跳过真实归档测试，未设置 RUST_GAME");
        return;
    };
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let config = Config::load(&workspace).expect("oracle configuration");
    let tools = config.node_repo.join("tools");
    let baseline = env::var_os("RUST_P1_BASELINE").map_or_else(|| game.clone(), PathBuf::from);
    let vanilla_update = game_archive(&baseline, "update.rpf");
    let vanilla_update2 = game_archive(&baseline, "update2.rpf");
    let vanilla_cache = baseline.join("rpf.cache");
    let game_update = game_archive(&game, "update.rpf");
    let game_update2 = game_archive(&game, "update2.rpf");
    for path in [
        &config.container,
        &game_update,
        &game_update2,
        &vanilla_update,
        &vanilla_update2,
        &vanilla_cache,
    ] {
        if !path.is_file() {
            println!("跳过真实归档测试，缺少 {}", path.display());
            return;
        }
    }
    let keys = Arc::new(NgKeys::from_container(&config.container).expect("container keys"));
    for path in [
        &game_update,
        &game_update2,
        &vanilla_update,
        &vanilla_update2,
    ] {
        verify_counts(&tools, path, &keys).expect("match Node entry counts");
    }
    let root = Path::new("D:/AI-Outputs/_tmp/rust-p1");
    let directory = fixture::new_run(root).expect("test directory");
    let id = directory
        .file_name()
        .and_then(|name| name.to_str())
        .expect("test ID");
    let result = roundtrip(
        &directory,
        &tools,
        &vanilla_update,
        &vanilla_update2,
        &vanilla_cache,
        &keys,
    );
    fixture::clean(root, id).expect("clean test output");
    result.expect("real RPF roundtrip");
}

fn game_archive(root: &Path, name: &str) -> PathBuf {
    let nested = root.join("update").join(name);
    if nested.is_file() {
        nested
    } else {
        root.join(name)
    }
}

fn verify_counts(tools: &Path, path: &Path, keys: &Arc<NgKeys>) -> TestResult {
    let script = r#"
        import { pathToFileURL } from 'node:url';
        const {open} = await import(pathToFileURL(process.argv[1]));
        const count = node => node.entries.length + node.children.reduce((n, child) => n + count(child.rpf), 0);
        const r = open(process.argv[2]);
        console.log(r.root.entries.length, count(r.root), r.root.children.length);
        r.close();
    "#;
    let mut command = Command::new("node");
    command
        .args(["--input-type=module", "-e", script])
        .arg(tools.join("rpf.mjs"))
        .arg(path);
    let expected = node(command)?;
    let archive = Archive::open(path, Arc::clone(keys))?;
    let actual = format!(
        "{} {} {}",
        archive.root().entry_count(),
        archive
            .archives()
            .map(rpf::ArchiveNode::entry_count)
            .sum::<usize>(),
        archive.direct_children().count()
    );
    assert_eq!(actual, expected.trim(), "{}", path.display());
    println!(
        "TOC {} — root / recursive / children {actual}",
        path.display()
    );
    Ok(())
}

fn roundtrip(
    directory: &Path,
    tools: &Path,
    source: &Path,
    update2: &Path,
    cache: &Path,
    keys: &Arc<NgKeys>,
) -> TestResult {
    let baseline = Archive::open(source, Arc::clone(keys))?;
    let destination = directory.join("update.rpf");
    let empty = ChangeSet::default();
    let options = WriteOptions {
        toc_reserve: 256 * 1024,
    };
    baseline.rewrite(&destination, &empty, options)?;
    let result = Archive::open(&destination, Arc::clone(keys))?;
    let comparison = compare_archives(&baseline, &result)?;
    assert!(
        comparison.differences.is_empty(),
        "{:?}",
        comparison.differences
    );
    let report = rpf::verify(&baseline, &result, &empty)?;
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    println!(
        "空变更相同 {}，仅存储字节不同 {}，回读 {report:?}",
        comparison.equal, comparison.storage_only
    );
    verify_cache(
        directory,
        tools,
        &destination,
        &result,
        cache,
        update2,
        keys,
    )?;
    drop(result);
    fs::remove_file(&destination)?;
    let start = Instant::now();
    let layout = baseline.rewrite(&destination, &empty, options)?;
    println!(
        "热缓存空变更重写 {:.3?}，{} 字节",
        start.elapsed(),
        layout.size
    );
    fs::remove_file(&destination)?;
    verify_edits(&baseline, &destination, keys, options, tools, source)?;
    verify_update2(directory, update2, keys)
}

fn verify_update2(directory: &Path, update2: &Path, keys: &Arc<NgKeys>) -> TestResult {
    let empty = ChangeSet::default();
    let other_source = Archive::open(update2, Arc::clone(keys))?;
    let other_path = directory.join("update2.rpf");
    other_source.rewrite(&other_path, &empty, WriteOptions::default())?;
    let other_output = Archive::open(&other_path, Arc::clone(keys))?;
    let other_report = rpf::verify(&other_source, &other_output, &empty)?;
    assert!(
        other_report.problems.is_empty(),
        "{:?}",
        other_report.problems
    );
    let other_diff = compare_archives(&other_source, &other_output)?;
    assert!(
        other_diff.differences.is_empty(),
        "{:?}",
        other_diff.differences
    );
    println!(
        "update2.rpf 空变更相同 {}，回读 {other_report:?}",
        other_diff.equal
    );
    Ok(())
}

fn verify_edits(
    baseline: &Archive,
    destination: &Path,
    keys: &Arc<NgKeys>,
    options: WriteOptions,
    tools: &Path,
    source: &Path,
) -> TestResult {
    let (changes, paths) = three_edits(baseline)?;
    let [root, inner, added] = paths.each_ref().map(String::as_str);
    let layout = baseline.rewrite(destination, &changes, options)?;
    assert_eq!(
        layout
            .entries
            .iter()
            .max_by_key(|entry| entry.offset)
            .map(|entry| entry.path.as_str()),
        Some(added)
    );
    let output = Archive::open(destination, Arc::clone(keys))?;
    let comparison = compare_archives(baseline, &output)?;
    let mut expected = [root, inner, added];
    expected.sort_unstable();
    let actual: Vec<_> = comparison
        .differences
        .iter()
        .map(|entry| entry.entry.as_str())
        .collect();
    assert_eq!(expected.as_slice(), actual);
    assert_eq!(
        (
            comparison.only_left,
            comparison.only_right,
            comparison.different
        ),
        (0, 1, 2)
    );
    let report = rpf::verify(baseline, &output, &changes)?;
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    println!("三条变更 {:?}，回读 {report:?}", comparison.differences);
    verify_node_payloads(tools, source, destination, [root, inner, added])
}

fn three_edits(baseline: &Archive) -> Result<(ChangeSet, [String; 3]), rpf::Error> {
    let root = "common/data/gameconfig.xml";
    let nested = baseline
        .entries()
        .find(|entry| {
            entry.owner().path().contains("/lang/")
                && matches!(entry.entry().kind(), EntryKind::Binary { .. })
                && entry.entry().path().ends_with("global.gxt2")
                && entry.entry().stored_len() > 16
        })
        .expect("nested language entry");
    let inner = nested.entry().path().to_owned();
    let added = "common/data/rust-p1-test.txt";
    let mut changes = ChangeSet::default();
    let mut text = baseline.read(root)?;
    text.extend(b"\n<!-- Rust P1 fixture -->\n");
    changes.edit(root, text)?;
    let mut data = nested.read()?;
    data.push(0);
    changes.edit(&inner, data)?;
    changes.put(
        added,
        NewEntry::Binary {
            bytes: b"Rust P1 fixture\n".to_vec(),
            storage: Storage::NG_DEFLATE,
        },
    )?;
    changes.store_last(added)?;
    Ok((changes, [root.into(), inner, added.into()]))
}

fn verify_node_payloads(
    tools: &Path,
    source: &Path,
    output: &Path,
    paths: [&str; 3],
) -> TestResult {
    let script = r#"
        import { pathToFileURL } from 'node:url';
        import assert from 'node:assert/strict';
        const [tool, src, out, first, inner, added] = process.argv.slice(1);
        const { open, fileData, find } = await import(pathToFileURL(tool));
        const original = open(src), edited = open(out);
        const index = file => new Map(find(file.root, /./).map(({rpf, e}) =>
            [(rpf.path + '/' + e.path).replaceAll('\\', '/').toLowerCase().split('/').slice(1).join('/'),
             () => fileData(file.fd, rpf, e)]));
        const a = index(original), b = index(edited);
        assert(b.get(first)().equals(Buffer.concat([a.get(first)(), Buffer.from('\n<!-- Rust P1 fixture -->\n')])), first);
        assert(b.get(inner)().equals(Buffer.concat([a.get(inner)(), Buffer.from([0])])), inner);
        assert(b.get(added)().equals(Buffer.from('Rust P1 fixture\n')), added);
        original.close();
        edited.close();
        console.log('Node payload readback: 3/3');
    "#;
    let mut command = Command::new("node");
    command
        .args(["--input-type=module", "-e", script])
        .arg(tools.join("rpf.mjs"))
        .arg(source)
        .arg(output)
        .args(paths);
    print!("{}", node(command)?);
    Ok(())
}

fn verify_cache(
    directory: &Path,
    tools: &Path,
    archive_path: &Path,
    archive: &Archive,
    original: &Path,
    update2: &Path,
    keys: &Arc<NgKeys>,
) -> TestResult {
    let base = fs::read(original)?;
    assert!(cache::verify_checksum(&base)?);
    let mut model = Cache::parse(&base)?;
    let replacement = model.replace_archive(archive)?;
    let encoded = model.encode()?;
    assert!(cache::verify_checksum(&encoded)?);
    let node_path = directory.join("node.cache");
    let mut command = Command::new("node");
    command
        .arg(tools.join("cachebuild.mjs"))
        .arg(original)
        .arg(archive_path)
        .arg(&node_path);
    print!("{}", node(command)?);
    let expected = fs::read(&node_path)?;
    let node_model = Cache::parse(&expected)?;
    assert!(model.chunks() == node_model.chunks(), "TTSC/子 TOC 块不同");
    assert!(
        encoded == expected,
        "rpf.cache 字节不同，Rust/Node 长度 {}/{}，首个差异 {:?}",
        encoded.len(),
        expected.len(),
        encoded.iter().zip(&expected).position(|(a, b)| a != b)
    );
    let rust_path = directory.join("rust.cache");
    fs::write(&rust_path, &encoded)?;
    let archives = |cache_path| Archives {
        update: archive_path.into(),
        update2: update2.into(),
        cache: cache_path,
        update2_generated: false,
    };
    let comp = RpfComparator::new(Arc::clone(keys));
    assert!(
        comp.compare(&archives(node_path), &archives(rust_path))?
            .is_empty()
    );
    println!(
        "cache {} 块全部相同，{} 字节逐字节相同，直接子项 {}",
        model.chunks().len(),
        encoded.len(),
        replacement.children
    );
    Ok(())
}

fn node(mut command: Command) -> Result<String, Box<dyn Error>> {
    let output = command.env("NODE_DISABLE_COMPILE_CACHE", "1").output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}
