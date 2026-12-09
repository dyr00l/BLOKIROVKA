//! Идентификация текущей сети без внешних API.
//! Ключ - локальная подсеть (например, `192.168.1.0/24`), этого достаточно,
//! чтобы запоминать стратегии для «дом / работа / мобильный телефон».

use std::net::UdpSocket;

pub fn current_id() -> String {
    // UDP-connect не отправляет пакеты, но заставляет ОС выбрать маршрут и адрес.
    let local = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("1.1.1.1:80")?;
            s.local_addr()
        })
        .ok()
        .map(|addr| addr.ip());

    match local {
        Some(std::net::IpAddr::V4(ip)) => {
            let o = ip.octets();
            if o[0] == 169 && o[1] == 254 {
                return "link-local".into();
            }
            format!("{}.{}.{}.0/24", o[0], o[1], o[2])
        }
        Some(std::net::IpAddr::V6(ip)) => {
            let text = ip.to_string();
            let mut parts: Vec<&str> = text.split(':').take(4).collect();
            while parts.len() < 4 {
                parts.push("0");
            }
            format!("{}::/64", parts.join(":"))
        }
        None => "unknown".into(),
    }
}

pub fn friendly_name(id: &str) -> String {
    if id == "unknown" {
        "сеть не определена".into()
    } else {
        id.to_string()
    }
}

/// Подсети наших туннелей: их нельзя считать «сетью пользователя», иначе
/// обученные стратегии теряются при включении TUN.
pub fn is_tunnel(id: &str) -> bool {
    id.starts_with("172.19.") || id.starts_with("198.18.") || id.starts_with("198.19.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_is_not_empty() {
        assert!(!current_id().is_empty());
    }
}
