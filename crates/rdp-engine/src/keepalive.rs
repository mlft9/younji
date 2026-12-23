//! Détection d'un serveur RDP disparu en pleine session.
//!
//! Une fois la session active, rien n'arrive du serveur quand l'écran ne change pas, et rien ne
//! part quand l'utilisateur ne touche à rien : un serveur coupé sans fermer la connexion (arrêt
//! brutal, câble, VM suspendue) laissait la session ouverte indéfiniment. Les keepalives TCP
//! sondent la connexion inactive ; sous Linux, `TCP_USER_TIMEOUT` borne aussi l'attente
//! d'accusé de réception quand l'utilisateur envoie des données (sinon jusqu'à 15 min de
//! retransmissions). Aucune donnée RDP n'est ajoutée : seul le système d'exploitation sonde.

use std::io;
use std::time::Duration;

use socket2::{SockRef, TcpKeepalive};
use tokio::net::TcpStream;

/// Inactivité avant la première sonde.
const IDLE: Duration = Duration::from_secs(15);
/// Intervalle entre deux sondes sans réponse.
const INTERVAL: Duration = Duration::from_secs(5);
/// Sondes sans réponse avant de déclarer la connexion perdue (environ 30 s au total).
const RETRIES: u32 = 3;
/// Linux : délai maximal d'attente d'un accusé de réception pour des données envoyées.
#[cfg(target_os = "linux")]
const USER_TIMEOUT: Duration = Duration::from_secs(30);

/// Active les keepalives TCP sur la connexion au serveur.
pub fn enable(stream: &TcpStream) -> io::Result<()> {
    let socket = SockRef::from(stream);
    let params = TcpKeepalive::new()
        .with_time(IDLE)
        .with_interval(INTERVAL)
        .with_retries(RETRIES);
    socket.set_tcp_keepalive(&params)?;
    #[cfg(target_os = "linux")]
    socket.set_tcp_user_timeout(Some(USER_TIMEOUT))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[tokio::test]
    async fn keepalives_are_enabled_on_the_server_connection() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        assert!(!SockRef::from(&stream).keepalive().unwrap(), "témoin");
        enable(&stream).unwrap();
        assert!(SockRef::from(&stream).keepalive().unwrap());
        #[cfg(target_os = "linux")]
        assert_eq!(
            SockRef::from(&stream).tcp_user_timeout().unwrap(),
            Some(USER_TIMEOUT)
        );
    }
}
