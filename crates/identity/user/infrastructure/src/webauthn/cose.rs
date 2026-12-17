//! The COSE public key of a credential, as the CBOR bytes the PHP service stored
//! (`credentialPublicKey`) and the authenticator sent.

use std::collections::BTreeMap;

use serde_cbor_2::Value;
use webauthn_rs_core::proto::{COSEAlgorithm, COSEKey, COSEKeyType, ECDSACurve, EDDSACurve};

/// The COSE number of an algorithm that this service accepts.
const fn algorithm_number(algorithm: COSEAlgorithm) -> Option<i128> {
    match algorithm {
        COSEAlgorithm::ES256 => Some(-7),
        COSEAlgorithm::ES384 => Some(-35),
        COSEAlgorithm::ES521 => Some(-36),
        COSEAlgorithm::RS256 => Some(-257),
        COSEAlgorithm::EDDSA => Some(-8),
        COSEAlgorithm::RS384
        | COSEAlgorithm::RS512
        | COSEAlgorithm::PS256
        | COSEAlgorithm::PS384
        | COSEAlgorithm::PS512
        | COSEAlgorithm::INSECURE_RS1
        | COSEAlgorithm::PinUvProtocol => None,
    }
}

const fn ec2_curve_number(curve: &ECDSACurve) -> i128 {
    match curve {
        ECDSACurve::SECP256R1 => 1,
        ECDSACurve::SECP384R1 => 2,
        ECDSACurve::SECP521R1 => 3,
    }
}

const fn okp_curve_number(curve: &EDDSACurve) -> i128 {
    match curve {
        EDDSACurve::ED25519 => 6,
        EDDSACurve::ED448 => 7,
    }
}

const KEY_TYPE: i128 = 1;
const ALGORITHM: i128 = 3;
const CURVE_OR_MODULUS: i128 = -1;
const X_OR_EXPONENT: i128 = -2;
const Y: i128 = -3;
const TYPE_OKP: i128 = 1;
const TYPE_EC2: i128 = 2;
const TYPE_RSA: i128 = 3;

/// The key in `bytes`, or `None` when they are not a COSE key of a supported kind.
pub(super) fn decode(bytes: &[u8]) -> Option<COSEKey> {
    let value: Value = serde_cbor_2::from_slice(bytes).ok()?;
    COSEKey::try_from(&value).ok()
}

/// The CBOR bytes of `key`, in the layout the authenticators send (RFC 9053).
pub(super) fn encode(key: &COSEKey) -> Option<Vec<u8>> {
    let algorithm = algorithm_number(key.type_)?;
    let mut map = BTreeMap::new();
    match &key.key {
        COSEKeyType::EC_EC2(ec) => {
            map.insert(Value::Integer(KEY_TYPE), Value::Integer(TYPE_EC2));
            map.insert(Value::Integer(ALGORITHM), Value::Integer(algorithm));
            map.insert(
                Value::Integer(CURVE_OR_MODULUS),
                Value::Integer(ec2_curve_number(&ec.curve)),
            );
            map.insert(Value::Integer(X_OR_EXPONENT), Value::Bytes(ec.x.clone()));
            map.insert(Value::Integer(Y), Value::Bytes(ec.y.clone()));
        }
        COSEKeyType::RSA(rsa) => {
            map.insert(Value::Integer(KEY_TYPE), Value::Integer(TYPE_RSA));
            map.insert(Value::Integer(ALGORITHM), Value::Integer(algorithm));
            map.insert(
                Value::Integer(CURVE_OR_MODULUS),
                Value::Bytes(rsa.n.clone()),
            );
            map.insert(Value::Integer(X_OR_EXPONENT), Value::Bytes(rsa.e.to_vec()));
        }
        COSEKeyType::EC_OKP(okp) => {
            map.insert(Value::Integer(KEY_TYPE), Value::Integer(TYPE_OKP));
            map.insert(Value::Integer(ALGORITHM), Value::Integer(algorithm));
            map.insert(
                Value::Integer(CURVE_OR_MODULUS),
                Value::Integer(okp_curve_number(&okp.curve)),
            );
            map.insert(Value::Integer(X_OR_EXPONENT), Value::Bytes(okp.x.clone()));
        }
    }
    serde_cbor_2::to_vec(&Value::Map(map)).ok()
}

#[cfg(test)]
mod tests;
