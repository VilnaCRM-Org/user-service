<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Factory;

use App\Tests\Shared\Auth\Support\SoftwarePasskeyAuthenticator;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Infrastructure\Factory\PasskeyWebauthnFactory;
use Symfony\Component\Uid\Uuid;
use Webauthn\AuthenticatorAttestationResponse;
use Webauthn\CredentialRecord;
use Webauthn\PublicKeyCredential;
use Webauthn\TrustPath\EmptyTrustPath;

final class PasskeyWebauthnFactoryTest extends UnitTestCase
{
    public function testCreatesDistinctValidatorsOnEveryCall(): void
    {
        $factory = $this->createFactory();

        self::assertNotSame(
            $factory->createAttestationValidator(),
            $factory->createAttestationValidator()
        );
        self::assertNotSame(
            $factory->createAssertionValidator(),
            $factory->createAssertionValidator()
        );
    }

    public function testSerializerRoundTripsCredentialRecord(): void
    {
        $serializer = $this->createFactory()->createSerializer();
        $credentialId = $this->faker->sha256();
        $record = new CredentialRecord(
            $credentialId,
            'public-key',
            [],
            'none',
            new EmptyTrustPath(),
            Uuid::v4(),
            $this->faker->sha256(),
            $this->faker->uuid(),
            1
        );

        $decoded = $serializer->deserialize(
            $serializer->serialize($record, 'json'),
            CredentialRecord::class,
            'json'
        );

        self::assertInstanceOf(CredentialRecord::class, $decoded);
        self::assertSame($credentialId, $decoded->publicKeyCredentialId);
    }

    public function testSerializerDeserializesNoneAttestationCredential(): void
    {
        $credential = (new SoftwarePasskeyAuthenticator())->createRegistrationCredential([
            'challenge' => rtrim(strtr(base64_encode(random_bytes(32)), '+/', '-_'), '='),
        ]);

        $decoded = $this->createFactory()->createSerializer()->deserialize(
            json_encode($credential, JSON_THROW_ON_ERROR),
            PublicKeyCredential::class,
            'json'
        );

        self::assertInstanceOf(PublicKeyCredential::class, $decoded);
        $response = $decoded->response;
        self::assertInstanceOf(AuthenticatorAttestationResponse::class, $response);
        self::assertSame('none', $response->attestationObject->attStmt->fmt);
    }

    private function createFactory(): PasskeyWebauthnFactory
    {
        return new PasskeyWebauthnFactory(new PasskeyConfiguration(
            'localhost',
            'VilnaCRM User Service',
            ['https://localhost'],
            300,
            300
        ));
    }
}
