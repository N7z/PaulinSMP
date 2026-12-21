use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

const TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_PORT: u16 = 25565;
const PROTOCOL_1_21_1: i32 = 767;

#[derive(Debug, Clone)]
pub struct ServerStatus {
    pub version: String,
    pub players_online: u32,
    pub players_max: u32,
    pub motd: String,
    pub latency_ms: u128,
}

pub fn split_address(address: &str) -> (String, u16) {
    match address.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() => match port.parse() {
            Ok(port) => (host.to_string(), port),
            Err(_) => (address.to_string(), DEFAULT_PORT),
        },
        _ => (address.to_string(), DEFAULT_PORT),
    }
}

fn write_varint(out: &mut Vec<u8>, value: i32) {
    let mut value = value as u32;
    loop {
        if value & !0x7f == 0 {
            out.push(value as u8);
            return;
        }
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
}

fn read_varint(reader: &mut impl Read) -> Result<i32> {
    let mut result: u32 = 0;
    for position in 0..5 {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte)?;
        result |= ((byte[0] & 0x7f) as u32) << (7 * position);
        if byte[0] & 0x80 == 0 {
            return Ok(result as i32);
        }
    }
    bail!("varint grande demais")
}

fn packet(id: i32, body: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    write_varint(&mut payload, id);
    payload.extend_from_slice(body);
    let mut out = Vec::new();
    write_varint(&mut out, payload.len() as i32);
    out.extend_from_slice(&payload);
    out
}

fn handshake(host: &str, port: u16) -> Vec<u8> {
    let mut body = Vec::new();
    write_varint(&mut body, PROTOCOL_1_21_1);
    write_varint(&mut body, host.len() as i32);
    body.extend_from_slice(host.as_bytes());
    body.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut body, 1);
    packet(0x00, &body)
}

fn flatten_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().map(flatten_text).collect(),
        Value::Object(object) => {
            let mut text = object
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(extra) = object.get("extra") {
                text.push_str(&flatten_text(extra));
            }
            text
        }
        _ => String::new(),
    }
}

fn strip_formatting(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character == '§' {
            chars.next();
        } else {
            out.push(character);
        }
    }
    out.trim().to_string()
}

pub fn parse_status(json: &str, latency_ms: u128) -> Result<ServerStatus> {
    let value: Value = serde_json::from_str(json).context("resposta inválida do servidor")?;
    let players = value.get("players");
    Ok(ServerStatus {
        version: value
            .pointer("/version/name")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string(),
        players_online: players
            .and_then(|p| p.get("online"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32,
        players_max: players
            .and_then(|p| p.get("max"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32,
        motd: strip_formatting(&flatten_text(
            value.get("description").unwrap_or(&Value::Null),
        )),
        latency_ms,
    })
}

pub fn ping(address: &str) -> Result<ServerStatus> {
    let (host, port) = split_address(address);
    let target = (host.as_str(), port)
        .to_socket_addrs()
        .with_context(|| format!("não achei o endereço {host}"))?
        .next()
        .ok_or_else(|| anyhow!("não achei o endereço {host}"))?;

    let started = Instant::now();
    let mut stream =
        TcpStream::connect_timeout(&target, TIMEOUT).context("o servidor não respondeu")?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;

    let mut request = handshake(&host, port);
    request.extend_from_slice(&packet(0x00, &[]));
    stream.write_all(&request)?;

    let length = read_varint(&mut stream)?;
    if !(1..=1 << 21).contains(&length) {
        bail!("resposta com tamanho inválido");
    }
    let mut body = vec![0u8; length as usize];
    stream.read_exact(&mut body)?;
    let latency_ms = started.elapsed().as_millis();

    let mut cursor = body.as_slice();
    if read_varint(&mut cursor)? != 0x00 {
        bail!("resposta inesperada do servidor");
    }
    let text_length = read_varint(&mut cursor)? as usize;
    let text = cursor
        .get(..text_length)
        .ok_or_else(|| anyhow!("resposta cortada"))?;
    parse_status(&String::from_utf8_lossy(text), latency_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_host_and_port() {
        assert_eq!(
            split_address("enx-cirion-98.enx.host:10005"),
            ("enx-cirion-98.enx.host".to_string(), 10005)
        );
        assert_eq!(split_address("localhost"), ("localhost".to_string(), 25565));
    }

    #[test]
    fn varint_roundtrip() {
        for value in [0, 1, 127, 128, 255, 25565, 2097151, -1] {
            let mut bytes = Vec::new();
            write_varint(&mut bytes, value);
            assert_eq!(read_varint(&mut bytes.as_slice()).unwrap(), value);
        }
    }

    #[test]
    fn parses_status_with_component_motd() {
        let status = parse_status(
            r#"{"version":{"name":"1.21.1","protocol":767},"players":{"max":20,"online":3},"description":{"text":"§aPaulin","extra":[{"text":"SMP"}]}}"#,
            42,
        )
        .unwrap();
        assert_eq!(status.version, "1.21.1");
        assert_eq!(status.players_online, 3);
        assert_eq!(status.players_max, 20);
        assert_eq!(status.motd, "PaulinSMP");
    }
}
