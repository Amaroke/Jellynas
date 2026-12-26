pub fn demux(body: &[u8]) -> String {
    let framed = body.len() >= 8 && body[0] <= 2 && body[1..4] == [0, 0, 0];
    if !framed {
        return String::from_utf8_lossy(body).into_owned();
    }
    let mut text = Vec::new();
    let mut rest = body;
    while rest.len() >= 8 {
        let size = u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
        let end = (8 + size).min(rest.len());
        text.extend_from_slice(&rest[8..end]);
        rest = &rest[end..];
    }
    String::from_utf8_lossy(&text).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_lose_their_stream_headers() {
        let mut framed = vec![1, 0, 0, 0, 0, 0, 0, 6];
        framed.extend(b"hello\n");
        framed.extend([2, 0, 0, 0, 0, 0, 0, 4]);
        framed.extend(b"bye\n");
        assert_eq!("hello\nbye\n", demux(&framed));
        assert_eq!("plain tty\n", demux(b"plain tty\n"));
    }
}
