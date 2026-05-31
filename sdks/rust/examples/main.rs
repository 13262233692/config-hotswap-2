use config_hotswap_sdk::ConfigHotswap;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut client = ConfigHotswap::new(
        "http://localhost:8080".to_string(),
        "default".to_string(),
        "YOUR_TOKEN_HERE".to_string(),
    );

    client.on_any_change(|key, value, operation| {
        println!("Config changed: {} = {} ({})", key, value, operation);
    });

    client.on_change("feature.flag1", |key, value, operation| {
        println!("Feature flag changed: {} = {} ({})", key, value, operation);
    });

    client.init().await?;

    tokio::time::sleep(Duration::from_secs(2)).await;

    println!("All configs: {:?}", client.get_all());
    println!("feature.flag1: {:?}", client.get("feature.flag1"));
    println!("db.connection: {:?}", client.get("db.connection"));

    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        println!("Current configs: {:?}", client.get_all());
    }
}
