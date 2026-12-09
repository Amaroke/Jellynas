use std::fs::File;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn length(size: usize) -> Vec<u8> {
    if size < 0x80 {
        return vec![size as u8];
    }
    let bytes: Vec<u8> = size
        .to_be_bytes()
        .into_iter()
        .skip_while(|byte| *byte == 0)
        .collect();
    let mut out = vec![0x80 | bytes.len() as u8];
    out.extend(bytes);
    out
}

fn element(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(length(content.len()));
    out.extend(content);
    out
}

fn message(id: u8, operation: Vec<u8>) -> Vec<u8> {
    let mut content = element(0x02, &[id]);
    content.extend(operation);
    element(0x30, &content)
}

const PASSWORD_MODIFY: &str = "1.3.6.1.4.1.4203.1.11.1";

pub fn modify(id: u8, user: &str, password: &str) -> Vec<u8> {
    let mut value = element(0x80, user.as_bytes());
    value.extend(element(0x82, password.as_bytes()));
    let mut content = element(0x80, PASSWORD_MODIFY.as_bytes());
    content.extend(element(0x81, &element(0x30, &value)));
    message(id, element(0x77, &content))
}

fn header(bytes: &[u8]) -> Option<(usize, usize)> {
    let first = *bytes.get(1)?;
    if first < 0x80 {
        return Some((2, first as usize));
    }
    let count = (first & 0x7f) as usize;
    let size = bytes
        .get(2..2 + count)?
        .iter()
        .fold(0usize, |size, byte| (size << 8) | *byte as usize);
    Some((2 + count, size))
}

pub fn result(reply: &[u8]) -> Option<(usize, u8)> {
    let (start, size) = header(reply)?;
    let whole = reply.get(..start + size)?;
    let content = &whole[start..];
    let (id_start, id_size) = header(content)?;
    let operation = content.get(id_start + id_size..)?;
    let (op_start, _) = header(operation)?;
    let code = operation.get(op_start..op_start + 3)?;
    (code[0] == 0x0a && code[1] == 0x01).then_some((whole.len(), code[2]))
}

fn exchange(stream: &mut TcpStream, request: &[u8], what: &str) -> Result<(), String> {
    stream
        .write_all(request)
        .map_err(|error| format!("cannot send the {what} to lldap: {error}"))?;
    let mut reply = vec![];
    let mut buffer = [0u8; 1024];
    loop {
        if let Some((_, code)) = result(&reply) {
            return match code {
                0 => Ok(()),
                code => Err(format!("lldap refused the {what} with code {code}")),
            };
        }
        let read = stream
            .read(&mut buffer)
            .map_err(|error| format!("cannot read the reply of lldap to the {what}: {error}"))?;
        if read == 0 {
            return Err(format!("lldap closed the connection during the {what}"));
        }
        reply.extend(&buffer[..read]);
    }
}

pub fn change_password(
    address: &str,
    dn: &str,
    password: &str,
    user: &str,
    new: &str,
) -> Result<(), String> {
    let mut stream = TcpStream::connect(address)
        .map_err(|error| format!("cannot reach lldap at {address}: {error}"))?;
    let timeout = Some(Duration::from_secs(30));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    exchange(&mut stream, &bind(1, dn, password), "sign-in")?;
    exchange(&mut stream, &modify(2, user, new), "change of password")?;
    let _ = stream.write_all(&message(3, vec![0x42, 0x00]));
    Ok(())
}

pub fn random_password() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|error| format!("cannot draw a random password: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn bind(id: u8, dn: &str, password: &str) -> Vec<u8> {
    let mut content = element(0x02, &[3]);
    content.extend(element(0x04, dn.as_bytes()));
    content.extend(element(0x80, password.as_bytes()));
    message(id, element(0x60, &content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn server(codes: [u8; 2]) -> (String, thread::JoinHandle<Vec<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut received = vec![];
            for (index, code) in codes.into_iter().enumerate() {
                let mut buffer = [0u8; 512];
                let read = stream.read(&mut buffer).unwrap();
                received.push(buffer[..read].to_vec());
                let tag = if index == 0 { 0x61 } else { 0x78 };
                let id = index as u8 + 1;
                stream
                    .write_all(&[
                        0x30, 0x0c, 0x02, 0x01, id, tag, 0x07, 0x0a, 0x01, code, 0x04, 0x00, 0x04,
                        0x00,
                    ])
                    .unwrap();
                if code != 0 {
                    break;
                }
            }
            received
        });
        (address, handle)
    }

    #[test]
    fn a_password_is_changed_after_signing_in() {
        let (address, handle) = server([0, 0]);
        let found = change_password(
            &address,
            "uid=policy,ou=people,dc=x",
            "secret",
            "uid=yann,ou=people,dc=x",
            "new",
        );
        assert_eq!(Ok(()), found);
        let received = handle.join().unwrap();
        assert_eq!(bind(1, "uid=policy,ou=people,dc=x", "secret"), received[0]);
        assert_eq!(modify(2, "uid=yann,ou=people,dc=x", "new"), received[1]);
    }

    #[test]
    fn a_refused_sign_in_stops_the_change() {
        let (address, handle) = server([49, 0]);
        let found = change_password(
            &address,
            "uid=policy,ou=people,dc=x",
            "bad",
            "uid=yann,ou=people,dc=x",
            "new",
        );
        assert!(found.unwrap_err().contains("49"));
        assert_eq!(1, handle.join().unwrap().len());
    }

    #[cfg(unix)]
    #[test]
    fn a_random_password_is_long_and_new_each_time() {
        let first = random_password().unwrap();
        assert_eq!(64, first.len());
        assert_ne!(first, random_password().unwrap());
    }

    #[test]
    fn a_simple_bind_is_encoded_as_ldap_expects() {
        let mut expected = vec![
            0x30, 0x21, 0x02, 0x01, 0x01, 0x60, 0x1c, 0x02, 0x01, 0x03, 0x04, 0x14,
        ];
        expected.extend(b"uid=a,ou=people,dc=x");
        expected.extend([0x80, 0x01, b'p']);
        assert_eq!(expected, bind(1, "uid=a,ou=people,dc=x", "p"));
    }

    #[test]
    fn a_password_change_is_the_extended_operation_of_rfc_3062() {
        let mut expected = vec![0x30, 0x3b, 0x02, 0x01, 0x02, 0x77, 0x36, 0x80, 0x17];
        expected.extend(b"1.3.6.1.4.1.4203.1.11.1");
        expected.extend([0x81, 0x1b, 0x30, 0x19, 0x80, 0x14]);
        expected.extend(b"uid=a,ou=people,dc=x");
        expected.extend([0x82, 0x01, b'n']);
        assert_eq!(expected, modify(2, "uid=a,ou=people,dc=x", "n"));
    }

    #[test]
    fn a_long_value_takes_a_long_length() {
        let password = "p".repeat(200);
        let found = bind(1, "d", &password);
        assert_eq!([0x30, 0x81, 0xd7], found[..3]);
        assert_eq!(
            [0x80, 0x81, 0xc8],
            found[found.len() - 203..found.len() - 200]
        );
    }

    #[test]
    fn the_result_code_of_a_reply_is_read() {
        let success = [
            0x30, 0x0c, 0x02, 0x01, 0x01, 0x61, 0x07, 0x0a, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00,
        ];
        assert_eq!(Some((14, 0)), result(&success));
        let refused = [
            0x30, 0x84, 0x00, 0x00, 0x00, 0x0c, 0x02, 0x01, 0x02, 0x78, 0x07, 0x0a, 0x01, 0x32,
            0x04, 0x00, 0x04, 0x00,
        ];
        assert_eq!(Some((18, 50)), result(&refused));
        assert_eq!(None, result(&success[..5]));
    }
}
