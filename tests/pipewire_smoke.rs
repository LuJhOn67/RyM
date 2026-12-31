//! Manual audio-backend smoke test. Run only in an isolated PipeWire session.

#[test]
#[ignore = "requires an isolated PipeWire/ALSA output"]
fn rodio_backend_control() {
    let mut sink = rodio::DeviceSinkBuilder::open_default_sink().expect("open output");
    sink.log_on_drop(false);
    let player = rodio::Player::connect_new(sink.mixer());
    let silence = rodio::buffer::SamplesBuffer::new(std::num::NonZeroU16::new(2).unwrap(), std::num::NonZeroU32::new(48_000).unwrap(), vec![0.0; 48_000 * 2 * 10]);
    player.append(silence);
    player.play();
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert!(player.get_pos().as_secs_f32() > 0.1, "rodio backend position: {:?}", player.get_pos());
}

#[test]
#[ignore = "requires an isolated PipeWire/ALSA output"]
fn opens_and_plays_silent_audio() {
    let mut settings = rymplayer::fx::get();
    settings.skip_silence = false;
    rymplayer::fx::set(settings);
    let dir = std::env::temp_dir().join(format!("rym-pipewire-audio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("silence.wav");
    let samples = vec![0u8; 48_000 * 2 * 2 * 10];
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + samples.len()) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&192_000u32.to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(&samples);
    std::fs::write(&path, wav).unwrap();
    let mut audio = rymplayer::audio::Audio::new().expect("open PipeWire output");
    audio.play_file(&path, None).expect("play generated silence");
    let mut max_position = 0.0f32;
    let mut playing = false;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        max_position = max_position.max(audio.position());
        playing |= audio.is_playing();
    }
    assert!(max_position > 0.1, "audio position did not advance: {max_position}, playing={playing}");
    drop(audio);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
