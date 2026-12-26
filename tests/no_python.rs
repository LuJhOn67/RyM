//! An app can ship without Python tools. Its own test file: the switch is one for the process.

#[tokio::test]
async fn an_app_without_python_never_runs_the_tools() {
    use rymplayer::ytmusicapi::{Engine, engine, use_engine};
    rymplayer::no_python();
    use_engine(Engine::YtMusicApi);
    assert!(engine() == Engine::Builtin, "the Python finder is not used even when the settings ask for it");
    let video = rymplayer::video::links("jNQXAC9IVRw").await.unwrap_err().to_string();
    assert!(video.contains("without Python"), "{video}");
    let download = rymplayer::video::download("https://youtu.be/jNQXAC9IVRw", false).await.unwrap_err().to_string();
    assert!(download.contains("without Python"), "{download}");
}
