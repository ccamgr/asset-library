use super::*;

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct DuplicateCandidate {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) reasons: Vec<&'static str>,
}

fn copy_new_file(
    source: &Path,
    destination: &Path,
    copied: &mut Vec<PathBuf>,
) -> LibraryResult<()> {
    let mut input = File::open(source)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    copied.push(destination.to_path_buf());
    std::io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    Ok(())
}

pub(super) fn validate_merge_selection(
    connection: &Connection,
    request: &MergeAssetsRequest,
) -> LibraryResult<()> {
    if request.target_id == request.source_id || request.title.trim().is_empty() {
        return Err(LibraryError::Message(
            "統合先とアセット名を確認してください".into(),
        ));
    }
    if request
        .cover_asset_id
        .as_ref()
        .is_some_and(|id| id != &request.target_id && id != &request.source_id)
    {
        return Err(LibraryError::Message("カバー画像の選択が不正です".into()));
    }
    for file_id in &request.file_ids {
        let found: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM asset_files WHERE id=?1 AND asset_id IN (?2,?3))",
            params![file_id, request.target_id, request.source_id],
            |row| row.get(0),
        )?;
        if !found {
            return Err(LibraryError::Message(
                "選択したファイルが見つかりません".into(),
            ));
        }
    }
    for tag_id in &request.tag_ids {
        let found: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM asset_tags WHERE tag_id=?1 AND asset_id IN (?2,?3))",
            params![tag_id, request.target_id, request.source_id],
            |row| row.get(0),
        )?;
        if !found {
            return Err(LibraryError::Message("選択したタグが見つかりません".into()));
        }
    }
    if let Some(id) = &request.category_id {
        let found: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM categories WHERE id=?1)",
            params![id],
            |row| row.get(0),
        )?;
        if !found {
            return Err(LibraryError::Message(
                "選択したカテゴリが見つかりません".into(),
            ));
        }
    }
    for relation in &request.relations {
        let (outgoing, incoming) = match relation.direction.as_str() {
            "outgoing" => (true, false),
            "incoming" => (false, true),
            _ => return Err(LibraryError::Message("関連アセットの方向が不正です".into())),
        };
        let found: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM asset_relations WHERE relation_type=?1 AND ((?2 AND source_asset_id IN (?4,?5) AND target_asset_id=?3) OR (?6 AND target_asset_id IN (?4,?5) AND source_asset_id=?3)))",
            params![relation.relation_type, outgoing, relation.asset_id, request.target_id, request.source_id, incoming], |row| row.get(0),
        )?;
        if !found
            || relation.asset_id == request.target_id
            || relation.asset_id == request.source_id
        {
            return Err(LibraryError::Message(
                "選択した関連アセットが見つかりません".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn merge_selected_assets(
    database: &Path,
    root: &Path,
    request: &MergeAssetsRequest,
) -> LibraryResult<Vec<String>> {
    let target = &request.target_id;
    let source = &request.source_id;
    let target_dir = existing_asset_directory(root, target)?
        .ok_or_else(|| LibraryError::Message("統合先の保存フォルダが見つかりません".into()))?;
    let source_dir = existing_asset_directory(root, source)?
        .ok_or_else(|| LibraryError::Message("統合元の保存フォルダが見つかりません".into()))?;
    let mut connection = Connection::open(database)?;
    connection.execute_batch("PRAGMA foreign_keys=ON")?;
    let transaction = connection.transaction()?;
    let count: i64 = transaction.query_row(
        "SELECT COUNT(*) FROM assets WHERE id IN (?1,?2)",
        params![target, source],
        |row| row.get(0),
    )?;
    if count != 2 {
        return Err(LibraryError::Message("アセットが見つかりません".into()));
    }
    let observed_ids: HashSet<&str> = request
        .observed_metadata
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    if request.observed_metadata.len() != 2
        || !observed_ids.contains(target.as_str())
        || !observed_ids.contains(source.as_str())
    {
        return Err(LibraryError::Message(
            "比較したアセット情報が不足しています。統合画面を開き直してください".into(),
        ));
    }
    for observed in &request.observed_metadata {
        if observed.id != *target && observed.id != *source {
            return Err(LibraryError::Message("アセット情報が不正です".into()));
        }
        let actual: (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = transaction.query_row(
            "SELECT title,creator,product_url,note,cover_path FROM assets WHERE id=?1",
            params![observed.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        if actual
            != (
                observed.title.clone(),
                observed.creator.clone(),
                observed.product_url.clone(),
                observed.note.clone(),
                observed.cover_source_path.clone(),
            )
        {
            return Err(LibraryError::Message(
                "アセット情報が変更されました。統合画面を開き直してください".into(),
            ));
        }
    }
    for (id, expected) in [
        (target, request.target_updated_at),
        (source, request.source_updated_at),
    ] {
        let actual: i64 = transaction.query_row(
            "SELECT updated_at FROM assets WHERE id=?1",
            params![id],
            |row| row.get(0),
        )?;
        if actual != expected {
            return Err(LibraryError::Message(
                "アセットが変更されました。統合画面を開き直してください".into(),
            ));
        }
    }
    let actual_files: HashSet<String> = transaction
        .prepare("SELECT id FROM asset_files WHERE asset_id IN (?1,?2)")?
        .query_map(params![target, source], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let observed_files: HashSet<String> = request.observed_file_ids.iter().cloned().collect();
    if actual_files != observed_files {
        return Err(LibraryError::Message(
            "ファイル構成が変更されました。統合画面を開き直してください".into(),
        ));
    }
    let actual_tags: HashSet<String> = transaction
        .prepare("SELECT asset_id,tag_id FROM asset_tags WHERE asset_id IN (?1,?2)")?
        .query_map(params![target, source], |row| {
            Ok(format!(
                "{}\0{}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?
            ))
        })?
        .collect::<Result<_, _>>()?;
    let observed_tags: HashSet<String> = request.observed_tag_ids.iter().cloned().collect();
    if actual_tags != observed_tags {
        return Err(LibraryError::Message(
            "タグが変更されました。統合画面を開き直してください".into(),
        ));
    }
    let actual_categories: HashSet<String> = transaction
        .prepare("SELECT asset_id,category_id FROM asset_categories WHERE asset_id IN (?1,?2)")?
        .query_map(params![target, source], |row| {
            Ok(format!(
                "{}\0{}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?
            ))
        })?
        .collect::<Result<_, _>>()?;
    let observed_categories: HashSet<String> =
        request.observed_category_ids.iter().cloned().collect();
    if actual_categories != observed_categories {
        return Err(LibraryError::Message(
            "カテゴリが変更されました。統合画面を開き直してください".into(),
        ));
    }
    let mut actual_relations = HashSet::new();
    let rows = transaction.prepare("SELECT source_asset_id,target_asset_id,relation_type FROM asset_relations WHERE source_asset_id IN (?1,?2) OR target_asset_id IN (?1,?2)")?.query_map(params![target,source], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?)))?.collect::<Result<Vec<_>,_>>()?;
    for (from, to, kind) in rows {
        let outgoing = from == *target || from == *source;
        let other = if outgoing { to } else { from };
        if other != *target && other != *source {
            actual_relations.insert((
                other,
                kind,
                if outgoing {
                    "outgoing".to_owned()
                } else {
                    "incoming".to_owned()
                },
            ));
        }
    }
    let observed_relations: HashSet<_> = request
        .observed_relations
        .iter()
        .map(|r| {
            (
                r.asset_id.clone(),
                r.relation_type.clone(),
                r.direction.clone(),
            )
        })
        .collect();
    if actual_relations != observed_relations {
        return Err(LibraryError::Message(
            "関連アセットが変更されました。統合画面を開き直してください".into(),
        ));
    }
    validate_merge_selection(&transaction, request)?;
    let mut copied: Vec<PathBuf> = Vec::new();
    let mut obsolete: Vec<String> = Vec::new();
    let result = (|| -> LibraryResult<()> {
        let rows = transaction.prepare("SELECT id,asset_id,storage_mode,relative_path,original_filename FROM asset_files WHERE asset_id IN (?1,?2)")?
            .query_map(params![target,source], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,String>(4)?)))?
            .collect::<Result<Vec<_>,_>>()?;
        for (id, owner, mode, relative, original) in rows {
            if mode == "managed" && (owner == *source || !request.file_ids.contains(&id)) {
                if let Some(path) = &relative {
                    let directory = if owner == *source {
                        &source_dir
                    } else {
                        &target_dir
                    };
                    if Path::new(path)
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_)))
                        && root.join(path).starts_with(directory.join("files"))
                    {
                        obsolete.push(path.clone());
                    }
                }
            }
            if !request.file_ids.contains(&id) {
                transaction.execute("DELETE FROM asset_files WHERE id=?1", params![id])?;
            } else if owner == *source && mode == "managed" {
                let relative = relative
                    .ok_or_else(|| LibraryError::Message("ファイルのパスがありません".into()))?;
                if Path::new(&relative)
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_)))
                {
                    return Err(LibraryError::Message("ファイルのパスが不正です".into()));
                }
                let old = root.join(&relative);
                if !old.starts_with(&source_dir) || !old.is_file() {
                    return Err(LibraryError::Message(format!(
                        "統合元ファイルが見つかりません: {}",
                        display_path(&old)
                    )));
                }
                let directory = target_dir.join("files");
                fs::create_dir_all(&directory)?;
                let name =
                    available_filename(&directory, &safe_filename(Path::new(&original))?, None);
                let destination = directory.join(&name);
                copy_new_file(&old, &destination, &mut copied)?;
                let path =
                    asset_relative_path_in_directory(root, &target_dir, &format!("files/{name}"))?;
                transaction.execute(
                    "UPDATE asset_files SET asset_id=?1,relative_path=?2 WHERE id=?3",
                    params![target, path, id],
                )?;
            } else if owner == *source {
                transaction.execute(
                    "UPDATE asset_files SET asset_id=?1 WHERE id=?2",
                    params![target, id],
                )?;
            }
        }
        let old_covers = transaction.prepare("SELECT asset_id,cover_path FROM (SELECT id AS asset_id,cover_path FROM assets WHERE id IN (?1,?2)) WHERE cover_path IS NOT NULL")?
            .query_map(params![target,source], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
            .collect::<Result<Vec<_>,_>>()?;
        let cover = if let Some(owner) = &request.cover_asset_id {
            let relative: Option<String> = transaction.query_row(
                "SELECT cover_path FROM assets WHERE id=?1",
                params![owner],
                |r| r.get(0),
            )?;
            if owner == target {
                relative
            } else if let Some(relative) = relative {
                if Path::new(&relative)
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_)))
                {
                    return Err(LibraryError::Message("カバー画像のパスが不正です".into()));
                }
                let old = root.join(&relative);
                if !old.starts_with(&source_dir) || !old.is_file() {
                    return Err(LibraryError::Message("カバー画像が見つかりません".into()));
                }
                let name = available_filename(&target_dir, &safe_filename(&old)?, None);
                let destination = target_dir.join(&name);
                copy_new_file(&old, &destination, &mut copied)?;
                Some(asset_relative_path_in_directory(root, &target_dir, &name)?)
            } else {
                None
            }
        } else {
            None
        };
        for (owner, path) in old_covers {
            let directory = if owner == *source {
                &source_dir
            } else {
                &target_dir
            };
            if Some(&path) != cover.as_ref()
                && Path::new(&path)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
                && root.join(&path).starts_with(directory)
            {
                obsolete.push(path);
            }
        }
        transaction.execute("DELETE FROM asset_tags WHERE asset_id=?1", params![target])?;
        for id in &request.tag_ids {
            transaction.execute(
                "INSERT OR IGNORE INTO asset_tags VALUES (?1,?2)",
                params![target, id],
            )?;
        }
        transaction.execute(
            "DELETE FROM asset_categories WHERE asset_id=?1",
            params![target],
        )?;
        if let Some(id) = &request.category_id {
            transaction.execute(
                "INSERT INTO asset_categories VALUES (?1,?2)",
                params![target, id],
            )?;
        }
        let relations = transaction.prepare("SELECT source_asset_id,target_asset_id,relation_type,note,created_at FROM asset_relations WHERE source_asset_id IN (?1,?2) OR target_asset_id IN (?1,?2)")?
            .query_map(params![target,source], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,i64>(4)?)))?
            .collect::<Result<Vec<_>,_>>()?;
        transaction.execute("DELETE FROM asset_relations WHERE source_asset_id IN (?1,?2) OR target_asset_id IN (?1,?2)",params![target,source])?;
        for (from, to, kind, note, created) in relations {
            let outgoing = from == *target || from == *source;
            let other = if outgoing { &to } else { &from };
            if other == target || other == source {
                continue;
            }
            if request.relations.iter().any(|r| {
                r.asset_id == *other
                    && r.relation_type == kind
                    && r.direction == if outgoing { "outgoing" } else { "incoming" }
            }) {
                let (from, to) = if outgoing {
                    (target.as_str(), other.as_str())
                } else {
                    (other.as_str(), target.as_str())
                };
                transaction.execute(
                    "INSERT INTO asset_relations VALUES (?1,?2,?3,?4,?5)
                     ON CONFLICT(source_asset_id,target_asset_id,relation_type) DO UPDATE SET
                       note=CASE WHEN COALESCE(asset_relations.note,'')='' THEN excluded.note
                                 WHEN COALESCE(excluded.note,'')='' OR asset_relations.note=excluded.note THEN asset_relations.note
                                 ELSE asset_relations.note || char(10) || char(10) || excluded.note END",
                    params![from, to, kind, note, created],
                )?;
            }
        }
        transaction.execute("UPDATE assets SET title=?2,creator=?3,product_url=?4,note=?5,cover_path=?6,updated_at=?7 WHERE id=?1",params![target,request.title.trim(),request.creator,request.product_url,request.note,cover,unix_timestamp()])?;
        transaction.execute("DELETE FROM assets WHERE id=?1", params![source])?;
        transaction.commit()?;
        Ok(())
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for path in copied {
            if let Err(cleanup_error) = fs::remove_file(&path) {
                if cleanup_error.kind() != std::io::ErrorKind::NotFound {
                    failures.push(format!("{}: {cleanup_error}", display_path(&path)));
                }
            }
        }
        if !failures.is_empty() {
            return Err(LibraryError::Message(format!(
                "{error}。コピーしたファイルを削除できませんでした: {}",
                failures.join(" / ")
            )));
        }
        return Err(error);
    }
    let mut cleanup_failures = Vec::new();
    for path in obsolete {
        let referenced: bool = match connection.query_row("SELECT EXISTS(SELECT 1 FROM asset_files WHERE relative_path=?1 UNION ALL SELECT 1 FROM assets WHERE cover_path=?1)", params![path], |row| row.get(0)) {
            Ok(value) => value,
            Err(error) => { cleanup_failures.push(format!("{} の参照を確認できません: {error}", display_path(&root.join(&path)))); continue; }
        };
        if !referenced {
            let absolute = root.join(&path);
            if let Err(error) = fs::remove_file(&absolute) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    cleanup_failures.push(format!("{}: {error}", display_path(&absolute)));
                }
            }
        }
    }
    let _ = fs::remove_dir(source_dir.join("files"));
    let _ = fs::remove_dir(source_dir);
    Ok(cleanup_failures)
}

pub(super) fn find_duplicate_candidates(
    connection: &Connection,
    asset_id: &str,
) -> LibraryResult<Vec<DuplicateCandidate>> {
    let (title, creator, url): (String, Option<String>, Option<String>) = connection.query_row(
        "SELECT title, creator, product_url FROM assets WHERE id=?1",
        params![asset_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let files = connection
        .prepare("SELECT original_filename FROM asset_files WHERE asset_id=?1")?
        .query_map(params![asset_id], |row| row.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    let mut matching_file_assets = HashSet::new();
    if !files.is_empty() {
        let mut statement = connection
            .prepare("SELECT asset_id, original_filename FROM asset_files WHERE asset_id<>?1")?;
        let rows = statement.query_map(params![asset_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, name) = row?;
            if files.contains(&name) {
                matching_file_assets.insert(id);
            }
        }
    }
    let url = url.as_deref().and_then(product_urls::product_url_key);
    let mut statement =
        connection.prepare("SELECT id, title, creator, product_url FROM assets WHERE id<>?1")?;
    let rows = statement.query_map(params![asset_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut candidates = Vec::new();
    for row in rows {
        let (id, other_title, other_creator, other_url) = row?;
        let mut reasons = Vec::new();
        if url.is_some() && url == other_url.as_deref().and_then(product_urls::product_url_key) {
            reasons.push("url");
        }
        if !title.trim().is_empty()
            && title.trim() == other_title.trim()
            && creator.as_deref().is_some_and(|value| {
                !value.trim().is_empty()
                    && Some(value.trim()) == other_creator.as_deref().map(str::trim)
            })
        {
            reasons.push("title_creator");
        }
        if matching_file_assets.contains(&id) {
            reasons.push("filename");
        }
        if !reasons.is_empty() {
            candidates.push(DuplicateCandidate {
                id,
                title: other_title,
                reasons,
            });
        }
    }
    candidates.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_copy_does_not_overwrite_or_remove_existing_destination() {
        let root = std::env::temp_dir().join(format!("asset-merge-collision-{}", Uuid::now_v7()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source");
        let destination = root.join("destination");
        fs::write(&source, b"source").unwrap();
        fs::write(&destination, b"existing").unwrap();
        let mut copied = Vec::new();
        assert!(copy_new_file(&source, &destination, &mut copied).is_err());
        assert!(copied.is_empty());
        assert_eq!(fs::read(&destination).unwrap(), b"existing");
        fs::remove_dir_all(root).unwrap();
    }

    fn metadata(connection: &Connection, ids: [&str; 2]) -> Vec<MergeObservedMetadata> {
        ids.into_iter()
            .map(|id| {
                connection
                    .query_row(
                        "SELECT id,title,creator,product_url,note,cover_path FROM assets WHERE id=?1",
                        params![id],
                        |r| {
                            Ok(MergeObservedMetadata {
                                id: r.get(0)?,
                                title: r.get(1)?,
                                creator: r.get(2)?,
                                product_url: r.get(3)?,
                                note: r.get(4)?,
                                cover_source_path: r.get(5)?,
                            })
                        },
                    )
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn selected_merge_reports_cleanup_failure_without_rolling_back_committed_merge() {
        let root = std::env::temp_dir().join(format!("asset-merge-cleanup-{}", Uuid::now_v7()));
        let database = root.join(DATABASE_FILE);
        let storage = root.join("storage");
        prepare_library(&root, &database, &storage, &root.join("backups")).unwrap();
        let target = Uuid::now_v7().to_string();
        let source = Uuid::now_v7().to_string();
        let target_dir = asset_directory(&storage, &target).unwrap();
        let source_dir = asset_directory(&storage, &source).unwrap();
        fs::create_dir_all(target_dir.join("files/not-a-file.zip")).unwrap();
        fs::create_dir_all(source_dir.join("files")).unwrap();
        let connection = Connection::open(&database).unwrap();
        for id in [&target, &source] {
            connection
                .execute(
                    "INSERT INTO assets (id,title,created_at,updated_at) VALUES (?1,?1,0,0)",
                    params![id],
                )
                .unwrap();
        }
        connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,relative_path,original_filename,byte_size,created_at) VALUES ('file',?1,'managed',?2,'not-a-file.zip',0,0)", params![target,asset_relative_path(&target,"files/not-a-file.zip").unwrap()]).unwrap();
        let request = MergeAssetsRequest {
            target_id: target.clone(),
            source_id: source.clone(),
            target_updated_at: 0,
            source_updated_at: 0,
            title: "Merged".into(),
            creator: None,
            product_url: None,
            note: None,
            category_id: None,
            cover_asset_id: None,
            tag_ids: vec![],
            file_ids: vec![],
            observed_file_ids: vec!["file".into()],
            observed_tag_ids: vec![],
            observed_category_ids: vec![],
            observed_metadata: metadata(&connection, [&target, &source]),
            observed_relations: vec![],
            relations: vec![],
        };
        let warnings = merge_selected_assets(&database, &storage, &request).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("not-a-file.zip"));
        assert_eq!(count_assets(&database).unwrap(), 1);
        assert!(target_dir.join("files/not-a-file.zip").is_dir());
        drop(connection);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_merge_copies_chosen_cover_and_removes_unselected_files() {
        let root = std::env::temp_dir().join(format!("asset-merge-cover-{}", Uuid::now_v7()));
        let database = root.join(DATABASE_FILE);
        let storage = root.join("storage");
        prepare_library(&root, &database, &storage, &root.join("backups")).unwrap();
        let target = Uuid::now_v7().to_string();
        let source = Uuid::now_v7().to_string();
        let target_dir = asset_directory(&storage, &target).unwrap();
        let source_dir = asset_directory(&storage, &source).unwrap();
        fs::create_dir_all(target_dir.join("files")).unwrap();
        fs::create_dir_all(source_dir.join("files")).unwrap();
        fs::write(target_dir.join("files/unselected.zip"), b"unselected").unwrap();
        fs::write(source_dir.join("cover.jpg"), b"cover").unwrap();
        let connection = Connection::open(&database).unwrap();
        for id in [&target, &source] {
            connection
                .execute(
                    "INSERT INTO assets (id,title,created_at,updated_at) VALUES (?1,?1,0,0)",
                    params![id],
                )
                .unwrap();
        }
        connection
            .execute(
                "UPDATE assets SET cover_path=?2 WHERE id=?1",
                params![source, asset_relative_path(&source, "cover.jpg").unwrap()],
            )
            .unwrap();
        connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,relative_path,original_filename,byte_size,created_at) VALUES ('file',?1,'managed',?2,'unselected.zip',10,0)", params![target,asset_relative_path(&target,"files/unselected.zip").unwrap()]).unwrap();
        let request = MergeAssetsRequest {
            target_id: target.clone(),
            source_id: source.clone(),
            target_updated_at: 0,
            source_updated_at: 0,
            title: "Merged".into(),
            creator: None,
            product_url: None,
            note: None,
            category_id: None,
            cover_asset_id: Some(source.clone()),
            tag_ids: vec![],
            file_ids: vec![],
            observed_file_ids: vec!["file".into()],
            observed_tag_ids: vec![],
            observed_category_ids: vec![],
            observed_metadata: metadata(&connection, [&target, &source]),
            observed_relations: vec![],
            relations: vec![],
        };
        merge_selected_assets(&database, &storage, &request).unwrap();
        let path: String = connection
            .query_row(
                "SELECT cover_path FROM assets WHERE id=?1",
                params![target],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fs::read(storage.join(path)).unwrap(), b"cover");
        assert!(!target_dir.join("files/unselected.zip").exists());
        assert!(!source_dir.join("cover.jpg").exists());
        drop(connection);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_merge_rolls_back_previously_copied_files_on_failure() {
        let root = std::env::temp_dir().join(format!("asset-merge-rollback-{}", Uuid::now_v7()));
        let database = root.join(DATABASE_FILE);
        let storage = root.join("storage");
        prepare_library(&root, &database, &storage, &root.join("backups")).unwrap();
        let target = Uuid::now_v7().to_string();
        let source = Uuid::now_v7().to_string();
        let target_dir = asset_directory(&storage, &target).unwrap();
        let source_dir = asset_directory(&storage, &source).unwrap();
        fs::create_dir_all(target_dir.join("files")).unwrap();
        fs::create_dir_all(source_dir.join("files")).unwrap();
        fs::write(source_dir.join("files/first.zip"), b"source").unwrap();
        let connection = Connection::open(&database).unwrap();
        for id in [&target, &source] {
            connection
                .execute(
                    "INSERT INTO assets (id,title,created_at,updated_at) VALUES (?1,?1,0,0)",
                    params![id],
                )
                .unwrap();
        }
        for (id, name) in [("a-file", "first.zip"), ("b-file", "missing.zip")] {
            connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,relative_path,original_filename,byte_size,created_at) VALUES (?1,?2,'managed',?3,?4,6,0)", params![id,source,asset_relative_path(&source,&format!("files/{name}")).unwrap(),name]).unwrap();
        }
        let request = MergeAssetsRequest {
            target_id: target.clone(),
            source_id: source.clone(),
            target_updated_at: 0,
            source_updated_at: 0,
            title: "Merged".into(),
            creator: None,
            product_url: None,
            note: None,
            category_id: None,
            cover_asset_id: None,
            tag_ids: vec![],
            file_ids: vec!["a-file".into(), "b-file".into()],
            observed_file_ids: vec!["a-file".into(), "b-file".into()],
            observed_tag_ids: vec![],
            observed_category_ids: vec![],
            observed_metadata: metadata(&connection, [&target, &source]),
            observed_relations: vec![],
            relations: vec![],
        };
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        assert_eq!(count_assets(&database).unwrap(), 2);
        assert_eq!(fs::read_dir(target_dir.join("files")).unwrap().count(), 0);
        assert_eq!(
            fs::read(source_dir.join("files/first.zip")).unwrap(),
            b"source"
        );
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM asset_files WHERE asset_id=?1",
                params![source],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        drop(connection);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selected_merge_keeps_only_selected_records_and_edited_metadata() {
        let root = std::env::temp_dir().join(format!("asset-merge-selected-{}", Uuid::now_v7()));
        let database = root.join(DATABASE_FILE);
        let storage = root.join("storage");
        prepare_library(&root, &database, &storage, &root.join("backups")).unwrap();
        let target = Uuid::now_v7().to_string();
        let source = Uuid::now_v7().to_string();
        let other = Uuid::now_v7().to_string();
        let connection = Connection::open(&database).unwrap();
        for id in [&target, &source, &other] {
            connection
                .execute(
                    "INSERT INTO assets (id,title,created_at,updated_at) VALUES (?1,?1,0,0)",
                    params![id],
                )
                .unwrap();
        }
        for id in [&target, &source] {
            fs::create_dir_all(asset_directory(&storage, id).unwrap().join("files")).unwrap();
        }
        let relative = asset_relative_path(&source, "files/item.zip").unwrap();
        fs::write(storage.join(&relative), b"source").unwrap();
        connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,relative_path,original_filename,byte_size,created_at) VALUES ('file',?1,'managed',?2,'item.zip',6,0)",params![source,relative]).unwrap();
        connection
            .execute("INSERT INTO tags (id,name) VALUES ('tag','tag')", [])
            .unwrap();
        connection
            .execute("INSERT INTO asset_tags VALUES (?1,'tag')", params![source])
            .unwrap();
        connection
            .execute(
                "INSERT INTO asset_relations VALUES (?1,?2,'related_to','note',0)",
                params![source, other],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO asset_relations VALUES (?1,?2,'related_to','other note',0)",
                params![target, other],
            )
            .unwrap();
        let request = MergeAssetsRequest {
            target_id: target.clone(),
            source_id: source.clone(),
            target_updated_at: 0,
            source_updated_at: 0,
            title: "Edited".into(),
            creator: Some("Creator".into()),
            product_url: None,
            note: Some("Memo".into()),
            category_id: None,
            cover_asset_id: None,
            tag_ids: vec!["tag".into()],
            file_ids: vec!["file".into()],
            observed_file_ids: vec!["file".into()],
            observed_tag_ids: vec![format!("{source}\0tag")],
            observed_category_ids: vec![],
            observed_metadata: vec![
                MergeObservedMetadata {
                    id: target.clone(),
                    title: target.clone(),
                    creator: None,
                    product_url: None,
                    note: None,
                    cover_source_path: None,
                },
                MergeObservedMetadata {
                    id: source.clone(),
                    title: source.clone(),
                    creator: None,
                    product_url: None,
                    note: None,
                    cover_source_path: None,
                },
            ],
            observed_relations: vec![MergeRelationSelection {
                asset_id: other.clone(),
                relation_type: "related_to".into(),
                direction: "outgoing".into(),
            }],
            relations: vec![MergeRelationSelection {
                asset_id: other.clone(),
                relation_type: "related_to".into(),
                direction: "outgoing".into(),
            }],
        };
        connection
            .execute(
                "UPDATE assets SET updated_at=1 WHERE id=?1",
                params![source],
            )
            .unwrap();
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        assert_eq!(count_assets(&database).unwrap(), 3);
        connection
            .execute(
                "UPDATE assets SET updated_at=0 WHERE id=?1",
                params![source],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE assets SET title='changed' WHERE id=?1",
                params![source],
            )
            .unwrap();
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        connection
            .execute("UPDATE assets SET title=?1 WHERE id=?1", params![source])
            .unwrap();
        connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,external_path,original_filename,byte_size,created_at) VALUES ('new-file',?1,'external','/tmp/new','new',0,0)", params![source]).unwrap();
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        assert_eq!(count_assets(&database).unwrap(), 3);
        connection
            .execute("DELETE FROM asset_files WHERE id='new-file'", [])
            .unwrap();
        connection
            .execute(
                "INSERT INTO tags (id,name) VALUES ('new-tag','new-tag')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO asset_tags VALUES (?1,'new-tag')",
                params![source],
            )
            .unwrap();
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        assert_eq!(count_assets(&database).unwrap(), 3);
        connection
            .execute("DELETE FROM asset_tags WHERE tag_id='new-tag'", [])
            .unwrap();
        connection
            .execute(
                "UPDATE asset_tags SET asset_id=?1 WHERE asset_id=?2 AND tag_id='tag'",
                params![target, source],
            )
            .unwrap();
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        connection
            .execute(
                "UPDATE asset_tags SET asset_id=?1 WHERE asset_id=?2 AND tag_id='tag'",
                params![source, target],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO categories (id,name) VALUES ('new-category','new-category')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO asset_categories VALUES (?1,'new-category')",
                params![source],
            )
            .unwrap();
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        connection
            .execute(
                "DELETE FROM asset_categories WHERE category_id='new-category'",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO asset_relations VALUES (?1,?2,'requires',NULL,0)",
                params![target, other],
            )
            .unwrap();
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        assert_eq!(count_assets(&database).unwrap(), 3);
        connection
            .execute(
                "DELETE FROM asset_relations WHERE relation_type='requires'",
                [],
            )
            .unwrap();
        merge_selected_assets(&database, &storage, &request).unwrap();
        let (title, note): (String, String) = connection
            .query_row(
                "SELECT title,note FROM assets WHERE id=?1",
                params![target],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((title.as_str(), note.as_str()), ("Edited", "Memo"));
        let owner: String = connection
            .query_row(
                "SELECT asset_id FROM asset_files WHERE id='file'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(owner, target);
        assert!(asset_directory(&storage, &target)
            .unwrap()
            .join("files/item.zip")
            .is_file());
        assert!(!asset_directory(&storage, &source)
            .unwrap()
            .join("files/item.zip")
            .exists());
        let relation_count:i64 = connection.query_row("SELECT COUNT(*) FROM asset_relations WHERE source_asset_id=?1 AND target_asset_id=?2",params![target,other],|r|r.get(0)).unwrap();
        assert_eq!(relation_count, 1);
        let relation_note: String = connection
            .query_row(
                "SELECT note FROM asset_relations WHERE source_asset_id=?1 AND target_asset_id=?2",
                params![target, other],
                |r| r.get(0),
            )
            .unwrap();
        assert!(relation_note.contains("other note") && relation_note.contains("note"));
        assert_eq!(count_assets(&database).unwrap(), 2);
        drop(connection);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_files_and_relations_from_unrelated_assets() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        for id in ["a", "b", "c"] {
            connection
                .execute(
                    "INSERT INTO assets (id,title,created_at,updated_at) VALUES (?1,?1,0,0)",
                    params![id],
                )
                .unwrap();
        }
        connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,external_path,original_filename,byte_size,created_at) VALUES ('other','c','external','/tmp/file','file',0,0)", []).unwrap();
        connection
            .execute(
                "INSERT INTO asset_relations VALUES ('c','a','related_to',NULL,0)",
                [],
            )
            .unwrap();
        let mut request = MergeAssetsRequest {
            target_id: "a".into(),
            source_id: "b".into(),
            target_updated_at: 0,
            source_updated_at: 0,
            title: "Asset".into(),
            creator: None,
            product_url: None,
            note: None,
            category_id: None,
            cover_asset_id: None,
            tag_ids: vec![],
            file_ids: vec!["other".into()],
            observed_file_ids: vec![],
            observed_tag_ids: vec![],
            observed_category_ids: vec![],
            observed_metadata: metadata(&connection, ["a", "b"]),
            observed_relations: vec![],
            relations: vec![],
        };
        assert!(validate_merge_selection(&connection, &request).is_err());
        request.file_ids.clear();
        request.relations.push(MergeRelationSelection {
            asset_id: "c".into(),
            relation_type: "related_to".into(),
            direction: "outgoing".into(),
        });
        assert!(validate_merge_selection(&connection, &request).is_err());
        request.relations[0].direction = "incoming".into();
        assert!(validate_merge_selection(&connection, &request).is_ok());
    }

    #[test]
    fn merge_preserves_files_and_metadata_when_filenames_collide() {
        let root = std::env::temp_dir().join(format!("asset-merge-test-{}", Uuid::now_v7()));
        let database = root.join(DATABASE_FILE);
        let storage = root.join("storage");
        prepare_library(&root, &database, &storage, &root.join("backups")).unwrap();
        let target = Uuid::now_v7().to_string();
        let source = Uuid::now_v7().to_string();
        let target_dir = asset_directory(&storage, &target).unwrap();
        let source_dir = asset_directory(&storage, &source).unwrap();
        fs::create_dir_all(target_dir.join("files")).unwrap();
        fs::create_dir_all(source_dir.join("files")).unwrap();
        fs::write(target_dir.join("files/same.zip"), b"target").unwrap();
        fs::write(source_dir.join("files/same.zip"), b"source").unwrap();
        let connection = Connection::open(&database).unwrap();
        connection.execute("INSERT INTO assets (id,title,note,created_at,updated_at) VALUES (?1,'target','first',0,0), (?2,'source','second',0,0)", params![target, source]).unwrap();
        connection
            .execute("INSERT INTO tags (id,name) VALUES ('tag','tag')", [])
            .unwrap();
        connection
            .execute("INSERT INTO asset_tags VALUES (?1,'tag')", params![source])
            .unwrap();
        for (id, asset) in [("target-file", &target), ("source-file", &source)] {
            connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,relative_path,original_filename,byte_size,created_at) VALUES (?1,?2,'managed',?3,'same.zip',6,0)", params![id,asset,asset_relative_path(asset,"files/same.zip").unwrap()]).unwrap();
        }
        let request = MergeAssetsRequest {
            target_id: target.clone(),
            source_id: source.clone(),
            target_updated_at: 0,
            source_updated_at: 0,
            title: "target".into(),
            creator: None,
            product_url: None,
            note: Some("first\n\nsecond".into()),
            category_id: None,
            cover_asset_id: None,
            tag_ids: vec!["tag".into()],
            file_ids: vec!["target-file".into(), "source-file".into()],
            observed_file_ids: vec!["target-file".into(), "source-file".into()],
            observed_tag_ids: vec![format!("{source}\0tag")],
            observed_category_ids: vec![],
            observed_metadata: metadata(&connection, [&target, &source]),
            observed_relations: vec![],
            relations: vec![],
        };
        merge_selected_assets(&database, &storage, &request).unwrap();
        assert_eq!(count_assets(&database).unwrap(), 1);
        assert_eq!(
            fs::read(target_dir.join("files/same.zip")).unwrap(),
            b"target"
        );
        assert_eq!(
            fs::read(target_dir.join("files/same (2).zip")).unwrap(),
            b"source"
        );
        let note: String = connection
            .query_row(
                "SELECT note FROM assets WHERE id=?1",
                params![target],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(note, "first\n\nsecond");
        let tag_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM asset_tags WHERE asset_id=?1",
                params![target],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tag_count, 1);
        drop(connection);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_source_file_does_not_modify_database_or_existing_files() {
        let root = std::env::temp_dir().join(format!("asset-merge-test-{}", Uuid::now_v7()));
        let database = root.join(DATABASE_FILE);
        let storage = root.join("storage");
        prepare_library(&root, &database, &storage, &root.join("backups")).unwrap();
        let target = Uuid::now_v7().to_string();
        let source = Uuid::now_v7().to_string();
        let target_dir = asset_directory(&storage, &target).unwrap();
        let source_dir = asset_directory(&storage, &source).unwrap();
        fs::create_dir_all(target_dir.join("files")).unwrap();
        fs::create_dir_all(source_dir.join("files")).unwrap();
        let connection = Connection::open(&database).unwrap();
        for id in [&target, &source] {
            connection
                .execute(
                    "INSERT INTO assets (id,title,created_at,updated_at) VALUES (?1,?1,0,0)",
                    params![id],
                )
                .unwrap();
        }
        let path = asset_relative_path(&source, "files/missing.zip").unwrap();
        connection.execute("INSERT INTO asset_files (id,asset_id,storage_mode,relative_path,original_filename,byte_size,created_at) VALUES ('file',?1,'managed',?2,'missing.zip',10,0)", params![source,path]).unwrap();
        let request = MergeAssetsRequest {
            target_id: target.clone(),
            source_id: source.clone(),
            target_updated_at: 0,
            source_updated_at: 0,
            title: "target".into(),
            creator: None,
            product_url: None,
            note: None,
            category_id: None,
            cover_asset_id: None,
            tag_ids: vec![],
            file_ids: vec!["file".into()],
            observed_file_ids: vec!["file".into()],
            observed_tag_ids: vec![],
            observed_category_ids: vec![],
            observed_metadata: metadata(&connection, [&target, &source]),
            observed_relations: vec![],
            relations: vec![],
        };
        assert!(merge_selected_assets(&database, &storage, &request).is_err());
        assert_eq!(count_assets(&database).unwrap(), 2);
        assert_eq!(fs::read_dir(target_dir.join("files")).unwrap().count(), 0);
        drop(connection);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_candidates_by_booth_product_and_nonempty_metadata() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        for (id, title, creator, url) in [
            (
                "a",
                "Asset",
                Some("Creator"),
                Some("https://booth.pm/ja/items/123"),
            ),
            (
                "b",
                "Different",
                None,
                Some("https://example.booth.pm/items/123"),
            ),
            ("c", "Asset", Some("Creator"), None),
            ("d", "Asset", None, None),
        ] {
            connection.execute("INSERT INTO assets (id,title,creator,product_url,created_at,updated_at) VALUES (?1,?2,?3,?4,0,0)", params![id,title,creator,url]).unwrap();
        }
        let candidates = find_duplicate_candidates(&connection, "a").unwrap();
        assert_eq!(
            candidates,
            vec![
                DuplicateCandidate {
                    id: "b".into(),
                    title: "Different".into(),
                    reasons: vec!["url"]
                },
                DuplicateCandidate {
                    id: "c".into(),
                    title: "Asset".into(),
                    reasons: vec!["title_creator"]
                },
            ]
        );
    }
}
