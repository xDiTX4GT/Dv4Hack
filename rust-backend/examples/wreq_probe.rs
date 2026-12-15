//! Temporary probe: verifies that wreq + wreq-util compile and that a
//! Chrome 131 emulation profile can be built in this environment.
use std::time::Duration;

use wreq_util::Profile;

fn main() {
    let client = wreq::Client::builder()
        .emulation(Profile::Chrome131)
        .timeout(Duration::from_secs(20))
        .redirect(wreq::redirect::Policy::limited(10))
        .build()
        .expect("failed to build wreq client");
    drop(client);
    println!("wreq client with Chrome131 emulation built successfully");
}
