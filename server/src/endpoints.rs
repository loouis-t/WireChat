use std::collections::HashMap;
use std::io;

use tokio::process::Command;

const NO_ENDPOINT: &str = "(none)";

pub async fn of_interface(interface: &str) -> io::Result<HashMap<String, String>> {
    let output = Command::new("wg")
        .args(["show", interface, "endpoints"])
        .output()
        .await?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}

fn parse(output: &str) -> HashMap<String, String> {
    output
        .lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        .map(|(key, endpoint)| (key.trim(), endpoint.trim()))
        .filter(|(_, endpoint)| *endpoint != NO_ENDPOINT)
        .map(|(key, endpoint)| (key.to_string(), endpoint.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn keeps_peers_that_have_an_endpoint() {
        let parsed = parse("key1=\t203.0.113.7:51820\nkey2=\t(none)\n[2001:db8::1]:1");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed["key1="], "203.0.113.7:51820");
    }
}
