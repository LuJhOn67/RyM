//! RyM-Login: the Google sign-in window alone (WebKitGTK on Linux). The Linux apps are built
//! without a web view, so they open on systems without WebKitGTK; signing in runs this.

fn main() {
    rymplayer::login::run();
}
