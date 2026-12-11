//! FIDO2-Sicherheitsschlüssel (YubiKey & Co.) für SSH-Schlüssel vom Typ `sk-ssh-ed25519@openssh.com` und
//! `sk-ecdsa-sha2-nistp256@openssh.com` (OpenSSH `ssh-keygen -t ed25519-sk`). Der Schlüssel unterschreibt per
//! CTAP2 getAssertion; wie OpenSSH ist der clientDataHash SHA-256 der zu signierenden Daten.
//! Windows: webauthn.dll (normale Programme dürfen FIDO-Geräte nicht direkt öffnen; Windows fragt PIN und
//! Berührung selbst ab). macOS/Linux: USB-HID über ctap-hid-fido2. iOS: kein Zugang zu USB-HID.

/// OpenSSH-Schlüsselmerker (`flags` im Schlüssel): Berührung nötig, PIN bzw. Fingerabdruck nötig.
pub const SK_USER_PRESENCE_REQD: u8 = 0x01;
pub const SK_USER_VERIFICATION_REQD: u8 = 0x04;

pub struct Assertion {
    /// Authenticator-Daten: rpIdHash (32) | flags (1) | Zähler (4, big endian) | …
    pub auth_data: Vec<u8>,
    /// Ed25519: 64 Byte; ECDSA P-256: DER.
    pub signature: Vec<u8>,
}

/// Muss Sesam selbst nach PIN fragen und ans Berühren erinnern? (Windows hat ein eigenes Systemfenster.)
pub const ASK_HERE: bool = cfg!(any(target_os = "macos", target_os = "linux"));

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn get_assertion(rp_id: &str, client_data: &[u8], cred_id: &[u8], presence: bool, verify: bool, pin: Option<&str>) -> Result<Assertion, String> {
    use ctap_hid_fido2::fidokey::GetAssertionArgsBuilder;
    let devs: Vec<_> = ctap_hid_fido2::get_fidokey_devices().into_iter().map(|d| d.param).collect();
    if devs.is_empty() {
        return Err("Kein Sicherheitsschlüssel gefunden. Bitte einstecken und erneut verbinden.".into());
    }
    let mut cfg = ctap_hid_fido2::LibCfg::init();
    cfg.enable_keep_alive_msg = false;
    let key = ctap_hid_fido2::FidoKeyHidFactory::create_by_params(&devs, &cfg).map_err(|e| format!("Sicherheitsschlüssel: {e}"))?;
    let mut b = GetAssertionArgsBuilder::new(rp_id, client_data).credential_id(cred_id);
    b = match pin.filter(|_| verify) {
        Some(p) => b.pin(p),
        None => b.without_pin_and_uv(),
    };
    if !presence {
        b = b.without_up();
    }
    let a = key.get_assertion_with_args(&b.build()).map_err(|e| sk_err(&e.to_string()))?;
    let a = a.into_iter().next().ok_or("Sicherheitsschlüssel: keine Signatur")?;
    Ok(Assertion { auth_data: a.auth_data, signature: a.signature })
}

#[cfg(windows)]
pub fn get_assertion(rp_id: &str, client_data: &[u8], cred_id: &[u8], _presence: bool, verify: bool, _pin: Option<&str>) -> Result<Assertion, String> {
    use windows::Win32::Networking::WindowsWebServices::*;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::core::HSTRING;
    let rp = HSTRING::from(rp_id);
    let mut data = client_data.to_vec();
    let client = WEBAUTHN_CLIENT_DATA {
        dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
        cbClientDataJSON: data.len() as u32,
        pbClientDataJSON: data.as_mut_ptr(),
        pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
    };
    let mut id = cred_id.to_vec();
    let mut cred = WEBAUTHN_CREDENTIAL { dwVersion: WEBAUTHN_CREDENTIAL_CURRENT_VERSION, cbId: id.len() as u32, pbId: id.as_mut_ptr(), pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY };
    let opts = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS {
        // Version 1 reicht (Zeitlimit, Schlüsselliste, Bindung, Prüfung); neuere Felder bleiben ungelesen.
        dwVersion: WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS_VERSION_1,
        dwTimeoutMilliseconds: 60_000,
        CredentialList: WEBAUTHN_CREDENTIALS { cCredentials: 1, pCredentials: &mut cred },
        dwAuthenticatorAttachment: WEBAUTHN_AUTHENTICATOR_ATTACHMENT_CROSS_PLATFORM,
        dwUserVerificationRequirement: if verify { WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED } else { WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED },
        ..Default::default()
    };
    unsafe {
        let a = WebAuthNAuthenticatorGetAssertion(GetForegroundWindow(), &rp, &client, Some(&opts)).map_err(|e| sk_err(&e.message()))?;
        let r = &*a;
        let out = Assertion {
            auth_data: std::slice::from_raw_parts(r.pbAuthenticatorData, r.cbAuthenticatorData as usize).to_vec(),
            signature: std::slice::from_raw_parts(r.pbSignature, r.cbSignature as usize).to_vec(),
        };
        WebAuthNFreeAssertion(a);
        Ok(out)
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn get_assertion(_: &str, _: &[u8], _: &[u8], _: bool, _: bool, _: Option<&str>) -> Result<Assertion, String> {
    Err("Sicherheitsschlüssel für SSH gibt es auf diesem Gerät nicht (kein USB-Zugang für Apps). Bitte einen normalen SSH-Schlüssel verwenden.".into())
}

fn sk_err(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("no_credentials") || l.contains("no credentials") {
        "Dieser Sicherheitsschlüssel gehört nicht zur gewählten Schlüsseldatei.".into()
    } else if l.contains("pin_invalid") || l.contains("pin invalid") {
        "PIN des Sicherheitsschlüssels falsch.".into()
    } else if l.contains("pin_blocked") || l.contains("pin_auth_blocked") {
        "PIN des Sicherheitsschlüssels gesperrt (zu viele Fehlversuche). Schlüssel kurz abziehen und wieder einstecken.".into()
    } else if l.contains("timeout") || l.contains("cancel") || l.contains("not allowed") {
        "Sicherheitsschlüssel nicht bestätigt (abgebrochen oder Zeit abgelaufen).".into()
    } else {
        format!("Sicherheitsschlüssel: {e}")
    }
}

/// SSH-Signatur (`string alg, string sig, byte flags, uint32 counter`) aus der Antwort des Schlüssels.
pub fn ssh_signature(alg: &str, a: &Assertion) -> Result<Vec<u8>, String> {
    let d = &a.auth_data;
    if d.len() < 37 {
        return Err("Sicherheitsschlüssel: Antwort zu kurz".into());
    }
    let sig = if alg.starts_with("sk-ecdsa") { ecdsa_sig(&a.signature)? } else { a.signature.clone() };
    let mut out = Vec::new();
    put_str(&mut out, alg.as_bytes());
    put_str(&mut out, &sig);
    out.push(d[32]);
    out.extend_from_slice(&d[33..37]);
    Ok(out)
}

fn put_str(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(&(b.len() as u32).to_be_bytes());
    out.extend_from_slice(b);
}

/// DER `SEQUENCE { INTEGER r, INTEGER s }` → `mpint r, mpint s` (RFC 5656).
fn ecdsa_sig(der: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "Sicherheitsschlüssel: ECDSA-Signatur nicht lesbar".to_string();
    let int = |b: &[u8]| -> Result<(Vec<u8>, usize), String> {
        if b.len() < 2 || b[0] != 0x02 || b.len() < 2 + b[1] as usize || b[1] >= 0x80 {
            return Err(bad());
        }
        Ok((b[2..2 + b[1] as usize].to_vec(), 2 + b[1] as usize))
    };
    if der.len() < 2 || der[0] != 0x30 {
        return Err(bad());
    }
    let (r, n) = int(&der[2..])?;
    let (s, _) = int(&der[2 + n..])?;
    let mpint = |out: &mut Vec<u8>, v: &[u8]| {
        let v = &v[v.iter().position(|&x| x != 0).unwrap_or(v.len())..];
        let mut m = Vec::with_capacity(v.len() + 1);
        if v.first().is_some_and(|&x| x & 0x80 != 0) {
            m.push(0);
        }
        m.extend_from_slice(v);
        put_str(out, &m);
    };
    let mut out = Vec::new();
    mpint(&mut out, &r);
    mpint(&mut out, &s);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ed25519_signatur_wie_openssh() {
        let mut auth_data = vec![0u8; 32];
        auth_data.push(0x05);
        auth_data.extend_from_slice(&7u32.to_be_bytes());
        let s = ssh_signature("sk-ssh-ed25519@openssh.com", &Assertion { auth_data, signature: vec![9; 64] }).unwrap();
        assert_eq!(&s[..4], &26u32.to_be_bytes());
        assert_eq!(&s[30..34], &64u32.to_be_bytes());
        assert_eq!(s[98], 0x05);
        assert_eq!(&s[99..], &7u32.to_be_bytes());
    }

    #[test]
    fn ecdsa_der_zu_mpint() {
        // r mit führender Null (hohes Bit), s ohne
        let der = [0x30, 0x08, 0x02, 0x02, 0x00, 0x80, 0x02, 0x02, 0x00, 0x01];
        assert_eq!(ecdsa_sig(&der).unwrap(), [0, 0, 0, 2, 0, 0x80, 0, 0, 0, 1, 1]);
    }
}
