use serde_cbor_2::Value;
use webauthn_rs_core::proto::{
    COSEAlgorithm, COSEEC2Key, COSEKey, COSEKeyType, COSEOKPKey, COSERSAKey, ECDSACurve, EDDSACurve,
};

use super::{decode, encode};

/// A fresh P-256 key, so that the point is a valid one.
fn ec2_key() -> COSEKey {
    let secret = crypto_glue::ecdsa_p256::new_key();
    let point = crypto_glue::ecdsa_p256::EcdsaP256PublicSec1Point::from(&secret.public_key());
    COSEKey {
        type_: COSEAlgorithm::ES256,
        key: COSEKeyType::EC_EC2(COSEEC2Key {
            curve: ECDSACurve::SECP256R1,
            x: point.x().unwrap().to_vec(),
            y: point.y().unwrap().to_vec(),
        }),
    }
}

fn map_of(bytes: &[u8]) -> std::collections::BTreeMap<Value, Value> {
    let Value::Map(map) = serde_cbor_2::from_slice::<Value>(bytes).unwrap() else {
        panic!("not a map");
    };
    map
}

fn get(map: &std::collections::BTreeMap<Value, Value>, key: i128) -> &Value {
    map.get(&Value::Integer(key)).unwrap()
}

#[test]
fn an_ec2_key_round_trips_through_its_cose_bytes() {
    let key = ec2_key();

    let bytes = encode(&key).unwrap();

    assert_eq!(decode(&bytes), Some(key));
}

#[test]
fn an_ec2_key_is_laid_out_as_rfc_9053_names_it() {
    let key = ec2_key();
    let COSEKeyType::EC_EC2(ec) = &key.key else {
        panic!("not an EC2 key");
    };

    let map = map_of(&encode(&key).unwrap());

    assert_eq!(map.len(), 5);
    assert_eq!(get(&map, 1), &Value::Integer(2));
    assert_eq!(get(&map, 3), &Value::Integer(-7));
    assert_eq!(get(&map, -1), &Value::Integer(1));
    assert_eq!(get(&map, -2), &Value::Bytes(ec.x.clone()));
    assert_eq!(get(&map, -3), &Value::Bytes(ec.y.clone()));
}

#[test]
fn the_other_curves_have_their_cose_numbers() {
    for (curve, number) in [
        (ECDSACurve::SECP256R1, 1),
        (ECDSACurve::SECP384R1, 2),
        (ECDSACurve::SECP521R1, 3),
    ] {
        let key = COSEKey {
            type_: COSEAlgorithm::ES256,
            key: COSEKeyType::EC_EC2(COSEEC2Key {
                curve,
                x: vec![1],
                y: vec![2],
            }),
        };

        let map = map_of(&encode(&key).unwrap());

        assert_eq!(get(&map, -1), &Value::Integer(number));
    }
}

#[test]
fn an_rsa_key_is_laid_out_with_its_modulus_and_exponent() {
    let key = COSEKey {
        type_: COSEAlgorithm::RS256,
        key: COSEKeyType::RSA(COSERSAKey {
            n: vec![7; 256],
            e: [1, 0, 1],
        }),
    };

    let map = map_of(&encode(&key).unwrap());

    assert_eq!(get(&map, 1), &Value::Integer(3));
    assert_eq!(get(&map, 3), &Value::Integer(-257));
    assert_eq!(get(&map, -1), &Value::Bytes(vec![7; 256]));
    assert_eq!(get(&map, -2), &Value::Bytes(vec![1, 0, 1]));
}

#[test]
fn an_okp_key_is_laid_out_with_its_curve_and_coordinate() {
    for (curve, number) in [(EDDSACurve::ED25519, 6), (EDDSACurve::ED448, 7)] {
        let key = COSEKey {
            type_: COSEAlgorithm::EDDSA,
            key: COSEKeyType::EC_OKP(COSEOKPKey {
                curve,
                x: vec![9; 32],
            }),
        };

        let map = map_of(&encode(&key).unwrap());

        assert_eq!(get(&map, 1), &Value::Integer(1));
        assert_eq!(get(&map, 3), &Value::Integer(-8));
        assert_eq!(get(&map, -1), &Value::Integer(number));
        assert_eq!(get(&map, -2), &Value::Bytes(vec![9; 32]));
    }
}

#[test]
fn an_algorithm_the_service_does_not_accept_has_no_bytes() {
    for type_ in [
        COSEAlgorithm::RS384,
        COSEAlgorithm::RS512,
        COSEAlgorithm::PS256,
        COSEAlgorithm::PS384,
        COSEAlgorithm::PS512,
        COSEAlgorithm::INSECURE_RS1,
        COSEAlgorithm::PinUvProtocol,
    ] {
        let key = COSEKey {
            type_,
            key: COSEKeyType::RSA(COSERSAKey {
                n: vec![7; 256],
                e: [1, 0, 1],
            }),
        };

        assert_eq!(encode(&key), None);
    }
}

#[test]
fn the_other_accepted_algorithms_have_their_cose_numbers() {
    for (type_, number) in [
        (COSEAlgorithm::ES384, -35),
        (COSEAlgorithm::ES521, -36),
        (COSEAlgorithm::RS256, -257),
        (COSEAlgorithm::EDDSA, -8),
    ] {
        let key = COSEKey {
            type_,
            key: COSEKeyType::EC_EC2(COSEEC2Key {
                curve: ECDSACurve::SECP256R1,
                x: vec![1],
                y: vec![2],
            }),
        };

        assert_eq!(
            get(&map_of(&encode(&key).unwrap()), 3),
            &Value::Integer(number)
        );
    }
}

#[test]
fn bytes_that_are_not_a_cose_key_do_not_decode() {
    assert_eq!(decode(&[]), None);
    assert_eq!(decode(b"not cbor"), None);
    assert_eq!(
        decode(&serde_cbor_2::to_vec(&Value::Integer(1)).unwrap()),
        None
    );
}
