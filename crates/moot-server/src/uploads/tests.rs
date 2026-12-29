use super::*;
use crate::{Clock, store::Kind};

fn accounts() -> Arc<Store> {
    Store::in_memory(Kind::Server, Clock::default()).unwrap()
}

#[test]
fn initialization_is_separate_from_the_resolved_upload_settings() {
    use crate::settings::{Sources, choose, parse};

    let from = Sources {
        typed: &|_| None,
        env: &|_| None,
        wants: &|_| true,
        whole: &|path, _| Ok(path.into()),
        open: &|path, _| match path {
            "/id" => Ok(Some("not-a-real-id".into())),
            "/secret" => Ok(Some("not-a-real-secret".into())),
            _ => panic!("unexpected secret file"),
        },
    };
    let (local, _) = choose(&Default::default(), &from).unwrap();
    assert!(Uploads::from_config(&local, false).unwrap().is_local());
    assert!(Uploads::from_config(&local, true).is_err());

    let lines = parse(
        br#"
        uploads = "s3"
        upload_prefix = "team-1"
        s3_bucket = "team.uploads"
        s3_region = "eu-west-1"
        s3_access_key_id_file = "/id"
        s3_secret_access_key_file = "/secret"
    "#,
    )
    .unwrap();
    let (remote, _) = choose(&lines, &from).unwrap();
    for initialize in [false, true] {
        let uploads = Uploads::from_config(&remote, initialize).unwrap();
        assert_eq!(uploads.initialize, initialize);
        assert_eq!(uploads.target.unwrap().location, "s3/eu-west-1/team.uploads/team-1");
    }
}

#[tokio::test]
async fn only_an_explicit_first_start_can_claim_an_empty_prefix() {
    let db = accounts();
    let init = Uploads::in_memory();
    let ordinary = Uploads { initialize: false, ..init.clone() };
    assert!(ordinary.clone().open(&db).await.is_err());
    assert!(db.read(uploads::binding).await.unwrap().is_none());
    let remote = init.clone().open(&db).await.unwrap().unwrap();
    assert_eq!(ordinary.clone().open(&db).await.unwrap().unwrap().root, remote.root);
    assert!(Uploads::default().open(&db).await.is_err());
    assert!(init.clone().open(&accounts()).await.is_err());
    let mut elsewhere = init.clone();
    elsewhere.target.as_mut().unwrap().location = "another".into();
    assert!(elsewhere.open(&db).await.is_err());
    let marker = Path::from("test/owner");
    remote.client.delete(&marker).await.unwrap();
    assert!(init.open(&db).await.is_err());
    assert!(remote.client.get(&marker).await.is_err());
    remote.client.put(&marker, format!("moot uploads 1\n{}\n", auth::secret().unwrap()).into()).await.unwrap();
    assert!(ordinary.open(&db).await.is_err());
}

#[tokio::test]
async fn a_crash_after_claiming_the_prefix_needs_no_second_claim() {
    let db = accounts();
    let mut start = Uploads::in_memory();
    start.initialize = false;
    let id = auth::secret().unwrap();
    let marker = format!("moot uploads 1\n{id}\n");
    db.write(move |tx, _| uploads::bind(tx, "memory", &id)).await.unwrap();
    assert!(start.clone().open(&db).await.is_err());
    let target = start.target.as_ref().unwrap();
    target.client.put(&Path::from("test/owner"), marker.into()).await.unwrap();
    start.open(&db).await.unwrap();
    assert!(db.read(uploads::binding).await.unwrap().unwrap().2);
}

#[tokio::test]
async fn a_restart_collects_an_upload_interrupted_before_its_transaction() {
    use crate::{files::Files, store};
    use moot_api::Time;

    let data = tempfile::tempdir().unwrap();
    let staged = data.path().join("staged");
    std::fs::write(&staged, b"unfinished").unwrap();
    let key = "e".repeat(64);
    let mut start = Uploads::in_memory();
    let open = || Store::open(&data.path().join("server.db"), Kind::Server, Clock::default()).unwrap();
    {
        let db = open();
        let remote = start.clone().open(&db).await.unwrap().unwrap();
        remote.put(1, &key, &staged).await.unwrap();
        // The server dies before the file and generation can be published.
    }
    start.initialize = false;
    let db = open();
    let remote = start.open(&db).await.unwrap().unwrap();
    let workspace = Store::in_memory(Kind::Workspace, Clock::default()).unwrap();
    let files = Files::new(1, Some(data.path().join("files"))).with_remote(Some(remote.clone()), &workspace);
    assert!(workspace.read(store::all_named).await.unwrap().is_empty());
    assert_eq!(files.clean_up(&workspace, Time(0), vec![]).await.unwrap(), (0, 0));
    assert!(remote.read(1, &key, 0, 10).await.is_ok());
    assert_eq!(files.clean_up(&workspace, Time(i64::MAX), vec![]).await.unwrap(), (1, 10));
    assert!(remote.read(1, &key, 0, 10).await.is_err());
    assert_eq!(files.clean_up(&workspace, Time(i64::MAX), vec![]).await.unwrap(), (0, 0));
}

#[tokio::test]
async fn unrelated_objects_are_never_adopted_or_purged() {
    let db = accounts();
    let start = Uploads::in_memory();
    let client = start.target.as_ref().unwrap().client.clone();
    let other = Path::from("test/other");
    client.put(&other, "existing".into()).await.unwrap();
    assert!(start.clone().open(&db).await.is_err());
    assert!(db.read(uploads::binding).await.unwrap().is_none());
    client.delete(&other).await.unwrap();
    let remote = start.open(&db).await.unwrap().unwrap();
    let key = "a".repeat(64);
    let one = remote.root.clone().join("1").join(key.as_str());
    let ten = remote.root.clone().join("10").join(key.as_str());
    let unknown = remote.root.clone().join("1").join("not-an-upload");
    for path in [&other, &one, &ten, &unknown] {
        client.put(path, "data".into()).await.unwrap();
    }
    remote.purge(1).await.unwrap();
    remote.purge(1).await.unwrap();
    assert!(client.get(&one).await.is_err());
    for path in [&other, &ten, &unknown] {
        assert_eq!(client.get(path).await.unwrap().bytes().await.unwrap(), "data");
    }
}
