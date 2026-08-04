use std::fmt::Write as _;

const INITIAL_HASH: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const ROUND_CONSTANT: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

pub(super) fn digest_hex(message: &[u8]) -> String {
    let mut words = INITIAL_HASH;
    let bit_length = (message.len() as u64).wrapping_mul(8);
    let block_length = (message.len() + 9).div_ceil(64) * 64;
    let mut padded = Vec::with_capacity(block_length);
    padded.extend_from_slice(message);
    padded.push(0x80);
    padded.resize(block_length - 8, 0);
    padded.extend_from_slice(&bit_length.to_be_bytes());

    for block in padded.chunks_exact(64) {
        compress_block(&mut words, block);
    }

    let mut tagged = String::with_capacity(71);
    tagged.push_str("sha256:");
    for byte in words.into_iter().flat_map(u32::to_be_bytes) {
        write!(tagged, "{byte:02x}").expect("writing a digest to a string cannot fail");
    }
    tagged
}

#[expect(
    clippy::many_single_char_names,
    reason = "the compression variables follow the standard SHA-256 notation"
)]
fn compress_block(hash: &mut [u32; 8], block: &[u8]) {
    let mut schedule = [0_u32; 64];
    for (index, input) in block.chunks_exact(4).enumerate() {
        schedule[index] = u32::from_be_bytes([input[0], input[1], input[2], input[3]]);
    }
    for index in 16..64 {
        let lower = schedule[index - 15].rotate_right(7)
            ^ schedule[index - 15].rotate_right(18)
            ^ (schedule[index - 15] >> 3);
        let upper = schedule[index - 2].rotate_right(17)
            ^ schedule[index - 2].rotate_right(19)
            ^ (schedule[index - 2] >> 10);
        schedule[index] = schedule[index - 16]
            .wrapping_add(lower)
            .wrapping_add(schedule[index - 7])
            .wrapping_add(upper);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *hash;
    for (constant, word) in ROUND_CONSTANT.into_iter().zip(schedule) {
        let choose = (e & f) ^ (!e & g);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let upper = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let lower = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let first = h
            .wrapping_add(lower)
            .wrapping_add(choose)
            .wrapping_add(constant)
            .wrapping_add(word);
        let second = upper.wrapping_add(majority);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(first);
        d = c;
        c = b;
        b = a;
        a = first.wrapping_add(second);
    }

    for (target, compressed) in hash.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *target = target.wrapping_add(compressed);
    }
}

#[cfg(test)]
mod tests {
    use super::digest_hex;

    #[test]
    fn known_sha256_vectors_produce_standard_digests() {
        assert_eq!(
            digest_hex(b""),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            digest_hex(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
