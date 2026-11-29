<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Validator;

use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Infrastructure\Resolver\PasskeyCredentialResponseResolver;
use App\User\Infrastructure\Validator\PasskeyAssertionCredentialRecordValidator;
use App\User\Infrastructure\Validator\PasskeyAttestationCredentialRecordValidator;
use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Webauthn\AuthenticatorAssertionResponse;
use Webauthn\AuthenticatorAttestationResponse;

final class PasskeyCredentialRecordValidatorTest extends PasskeyCredentialValidatorTestCase
{
    public function testAttestationReturnsRecordFromLibraryValidator(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);
        $record = $this->createCredentialRecord($this->fixtures['rawCredentialId']);
        $this->expectAttestationVerification($response, $record);

        self::assertSame(
            $record,
            $this->createAttestationRecordValidator()->verify(
                $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
                ['id' => 'payload']
            )
        );
    }

    public function testAttestationRejectsAssertionResponse(): void
    {
        $this->jsonConverter->method('decodeCredential')->willReturn(
            $this->createPublicKeyCredential(
                $this->createMock(AuthenticatorAssertionResponse::class)
            )
        );

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Passkey attestation response is required.');

        $this->createAttestationRecordValidator()->verify(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testAssertionReturnsRecordFromLibraryValidator(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);
        $storedRecord = $this->createCredentialRecord($this->faker->sha256());
        $verifiedRecord = $this->createCredentialRecord($this->faker->sha256());
        $this->expectAssertionVerification($response, $storedRecord, $verifiedRecord);

        self::assertSame(
            $verifiedRecord,
            $this->createAssertionRecordValidator()->verify(
                $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
                $this->createStoredCredential(),
                ['id' => 'payload']
            )
        );
    }

    public function testAssertionRejectsAttestationResponse(): void
    {
        $this->jsonConverter->method('decodeCredential')->willReturn(
            $this->createPublicKeyCredential(
                $this->createMock(AuthenticatorAttestationResponse::class)
            )
        );

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Passkey assertion response is required.');

        $this->createAssertionRecordValidator()->verify(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            $this->createStoredCredential(),
            ['id' => 'payload']
        );
    }

    private function createAttestationRecordValidator(): PasskeyAttestationCredentialRecordValidator
    {
        return new PasskeyAttestationCredentialRecordValidator(
            $this->jsonConverter,
            $this->webauthnFactory,
            $this->createConfiguration(),
            new PasskeyCredentialResponseResolver()
        );
    }

    private function createAssertionRecordValidator(): PasskeyAssertionCredentialRecordValidator
    {
        return new PasskeyAssertionCredentialRecordValidator(
            $this->jsonConverter,
            $this->webauthnFactory,
            $this->createConfiguration(),
            new PasskeyCredentialResponseResolver()
        );
    }
}
