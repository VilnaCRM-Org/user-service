<?php

declare(strict_types=1);

namespace App\Tests\Shared\Auth\Support;

use CBOR\ByteStringObject;
use CBOR\MapItem;
use CBOR\MapObject;
use CBOR\NegativeIntegerObject;
use CBOR\TextStringObject;
use CBOR\UnsignedIntegerObject;
use OpenSSLAsymmetricKey;
use RuntimeException;

/**
 * Software WebAuthn authenticator (ES256 / P-256, "none" attestation) that
 * builds real registration and assertion responses, so the production
 * verification code can be exercised without mocks.
 *
 * Tampering is expressed through immutable "with" methods that return a copy.
 *
 * @psalm-type PublicKeyOptions array<string, array|bool|float|int|string|null>
 * @psalm-type CredentialInput array<string, array|bool|float|int|string|null>
 */
final class SoftwarePasskeyAuthenticator
{
    private const FLAG_USER_PRESENT = 0x01;
    private const FLAG_USER_VERIFIED = 0x04;
    private const FLAG_ATTESTED_CREDENTIAL_DATA = 0x40;
    private const COSE_KEY_TYPE_EC2 = 2;
    private const COSE_ALGORITHM_ES256 = -7;
    private const COSE_CURVE_P256 = 1;
    private const COORDINATE_LENGTH = 32;

    private OpenSSLAsymmetricKey $privateKey;
    private string $credentialId;
    private string $aaguid;
    private bool $userVerified = true;
    private bool $validSignature = true;

    public function __construct(
        private string $rpId = 'localhost',
        private string $origin = 'http://localhost'
    ) {
        $this->credentialId = random_bytes(32);
        $this->aaguid = random_bytes(16);
        $this->privateKey = $this->generateKey();
    }

    public function withOrigin(string $origin): self
    {
        $copy = clone $this;
        $copy->origin = $origin;

        return $copy;
    }

    public function withRpId(string $rpId): self
    {
        $copy = clone $this;
        $copy->rpId = $rpId;

        return $copy;
    }

    public function withoutUserVerification(): self
    {
        $copy = clone $this;
        $copy->userVerified = false;

        return $copy;
    }

    public function withInvalidSignature(): self
    {
        $copy = clone $this;
        $copy->validSignature = false;

        return $copy;
    }

    public function credentialId(): string
    {
        return $this->encode($this->credentialId);
    }

    /**
     * @param PublicKeyOptions $publicKey creation options returned by an options endpoint
     *
     * @return CredentialInput
     */
    public function createRegistrationCredential(array $publicKey, int $signCount = 0): array
    {
        $clientData = $this->clientDataJson('webauthn.create', $this->challengeOf($publicKey));
        $authData = $this->authenticatorData($signCount, true);
        $attestationObject = MapObject::create([
            MapItem::create(TextStringObject::create('fmt'), TextStringObject::create('none')),
            MapItem::create(TextStringObject::create('attStmt'), MapObject::create()),
            MapItem::create(
                TextStringObject::create('authData'),
                ByteStringObject::create($authData)
            ),
        ]);

        return [
            'id' => $this->credentialId(),
            'rawId' => $this->credentialId(),
            'type' => 'public-key',
            'response' => [
                'attestationObject' => $this->encode((string) $attestationObject),
                'clientDataJSON' => $this->encode($clientData),
            ],
        ];
    }

    /**
     * @param PublicKeyOptions $publicKey request options returned by an options endpoint
     * @param string $userHandle raw user handle bytes (the user id stored at registration)
     *
     * @return CredentialInput
     */
    public function createAssertionCredential(
        array $publicKey,
        int $signCount,
        string $userHandle
    ): array {
        $clientData = $this->clientDataJson('webauthn.get', $this->challengeOf($publicKey));
        $authData = $this->authenticatorData($signCount, false);

        return [
            'id' => $this->credentialId(),
            'rawId' => $this->credentialId(),
            'type' => 'public-key',
            'response' => [
                'authenticatorData' => $this->encode($authData),
                'clientDataJSON' => $this->encode($clientData),
                'signature' => $this->encode($this->sign($authData, $clientData)),
                'userHandle' => $this->encode($userHandle),
            ],
        ];
    }

    private function generateKey(): OpenSSLAsymmetricKey
    {
        $key = openssl_pkey_new([
            'private_key_type' => OPENSSL_KEYTYPE_EC,
            'curve_name' => 'prime256v1',
        ]);

        if (!$key instanceof OpenSSLAsymmetricKey) {
            throw new RuntimeException('Unable to generate the P-256 test key.');
        }

        return $key;
    }

    private function authenticatorData(int $signCount, bool $withCredentialData): string
    {
        $data = hash('sha256', $this->rpId, true)
            . chr($this->flags($withCredentialData))
            . pack('N', $signCount);

        if (!$withCredentialData) {
            return $data;
        }

        return $data
            . $this->aaguid
            . pack('n', strlen($this->credentialId))
            . $this->credentialId
            . $this->coseKey();
    }

    private function flags(bool $withCredentialData): int
    {
        $flags = self::FLAG_USER_PRESENT;

        if ($this->userVerified) {
            $flags |= self::FLAG_USER_VERIFIED;
        }

        if ($withCredentialData) {
            $flags |= self::FLAG_ATTESTED_CREDENTIAL_DATA;
        }

        return $flags;
    }

    private function coseKey(): string
    {
        $details = openssl_pkey_get_details($this->privateKey);
        $coordinates = is_array($details) ? ($details['ec'] ?? []) : [];

        return (string) MapObject::create([
            $this->coseEntry(1, self::COSE_KEY_TYPE_EC2),
            $this->coseEntry(3, self::COSE_ALGORITHM_ES256),
            $this->coseEntry(-1, self::COSE_CURVE_P256),
            $this->coseEntry(-2, $this->pad((string) ($coordinates['x'] ?? ''))),
            $this->coseEntry(-3, $this->pad((string) ($coordinates['y'] ?? ''))),
        ]);
    }

    private function coseEntry(int $label, int|string $value): MapItem
    {
        return MapItem::create(
            $this->cborInteger($label),
            is_int($value) ? $this->cborInteger($value) : ByteStringObject::create($value)
        );
    }

    private function cborInteger(int $value): UnsignedIntegerObject|NegativeIntegerObject
    {
        return $value < 0
            ? NegativeIntegerObject::create($value)
            : UnsignedIntegerObject::create($value);
    }

    private function pad(string $coordinate): string
    {
        return str_pad($coordinate, self::COORDINATE_LENGTH, "\0", STR_PAD_LEFT);
    }

    private function clientDataJson(string $type, string $challenge): string
    {
        return json_encode([
            'type' => $type,
            'challenge' => $challenge,
            'origin' => $this->origin,
            'crossOrigin' => false,
        ], JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES);
    }

    private function sign(string $authData, string $clientData): string
    {
        $signedClientData = $this->validSignature ? $clientData : $clientData . 'tampered';
        $signature = '';

        if (!openssl_sign(
            $authData . hash('sha256', $signedClientData, true),
            $signature,
            $this->privateKey,
            OPENSSL_ALGO_SHA256
        )) {
            throw new RuntimeException('Unable to sign the test assertion.');
        }

        return $signature;
    }

    /**
     * @param PublicKeyOptions $publicKey
     */
    private function challengeOf(array $publicKey): string
    {
        $challenge = $publicKey['challenge'] ?? null;

        if (!is_string($challenge) || $challenge === '') {
            throw new RuntimeException('Passkey options do not contain a challenge.');
        }

        return $challenge;
    }

    private function encode(string $bytes): string
    {
        return rtrim(strtr(base64_encode($bytes), '+/', '-_'), '=');
    }
}
