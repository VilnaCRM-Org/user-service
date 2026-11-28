<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\User\Domain\Entity\PasskeyChallenge;
use LogicException;
use RuntimeException;
use stdClass;
use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;
use Webauthn\AuthenticatorAssertionResponse;
use Webauthn\AuthenticatorAssertionResponseValidator;
use Webauthn\AuthenticatorAttestationResponse;
use Webauthn\AuthenticatorAttestationResponseValidator;

final class PasskeyCredentialValidatorTest extends PasskeyCredentialValidatorTestCase
{
    public function testExtractCredentialIdReturnsEncodedRawId(): void
    {
        $credential = $this->createPublicKeyCredential(
            $this->createMock(AuthenticatorAssertionResponse::class)
        );
        $this->jsonTransformer->expects($this->once())
            ->method('decodeCredential')
            ->with(['id' => 'payload'])
            ->willReturn($credential);

        self::assertSame(
            $this->encoding->encode($this->fixtures['rawCredentialId']),
            $this->createValidator()->extractCredentialId(['id' => 'payload'])
        );
    }

    public function testExtractCredentialIdRejectsInvalidPayload(): void
    {
        $this->jsonTransformer->expects($this->once())
            ->method('decodeCredential')
            ->willThrowException(new RuntimeException('Broken payload.'));

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential payload.');

        $this->createValidator()->extractCredentialId(['id' => 'payload']);
    }

    public function testVerifyAttestationReturnsVerifiedCredential(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);
        $record = $this->createCredentialRecord($this->fixtures['rawCredentialId']);

        $this->expectAttestationVerification($response, $record);
        $this->jsonTransformer->method('encodeCredentialRecord')
            ->with($record)
            ->willReturn('record-json');

        $verified = $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );

        self::assertSame(
            $this->encoding->encode($this->fixtures['rawCredentialId']),
            $verified->getCredentialId()
        );
        self::assertSame('record-json', $verified->getCredentialRecord());
    }

    public function testVerifyAttestationRejectsAssertionResponse(): void
    {
        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential(
                $this->createMock(AuthenticatorAssertionResponse::class)
            ));

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Passkey attestation response is required.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationRejectsCredentialWithoutResponse(): void
    {
        $this->jsonTransformer->method('decodeCredential')->willReturn(new stdClass());

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential response.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationRejectsInvalidValidator(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')
            ->willReturn(new stdClass());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey attestation validator is invalid.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationRejectsInvalidValidatorResult(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')
            ->willReturn($this->createInvalidCredentialRecordValidator());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey attestation validator returned invalid record.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAttestationWrapsValidatorFailure(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);
        $validator = $this->createMock(AuthenticatorAttestationResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')->willReturn($validator);
        $validator->method('check')->willThrowException(new RuntimeException('Invalid signature.'));

        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential.');

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAssertionReturnsVerifiedCredential(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);
        $storedCredentialId = $this->faker->sha256();
        $verifiedCredentialId = $this->faker->sha256();
        $storedRecord = $this->createCredentialRecord($storedCredentialId);
        $verifiedRecord = $this->createCredentialRecord($verifiedCredentialId);

        $this->expectAssertionVerification($response, $storedRecord, $verifiedRecord);
        $this->jsonTransformer->method('encodeCredentialRecord')->with($verifiedRecord)
            ->willReturn('verified-record-json');

        $verified = $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );

        self::assertSame(
            $this->encoding->encode($verifiedCredentialId),
            $verified->getCredentialId()
        );
        self::assertSame('verified-record-json', $verified->getCredentialRecord());
    }

    public function testVerifyAssertionRejectsAttestationResponse(): void
    {
        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential(
                $this->createMock(AuthenticatorAttestationResponse::class)
            ));

        $this->expectException(BadRequestHttpException::class);
        $this->expectExceptionMessage('Passkey assertion response is required.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    public function testVerifyAssertionRejectsInvalidValidator(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->webauthnFactory->method('createAssertionValidator')
            ->willReturn(new stdClass());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey assertion validator is invalid.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    public function testVerifyAssertionRejectsInvalidValidatorResult(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCredentialRecord')
            ->willReturn($this->createCredentialRecord($this->faker->sha256()));
        $this->jsonTransformer->method('decodeRequestOptions')
            ->willReturn($this->createRequestOptions());
        $this->webauthnFactory->method('createAssertionValidator')
            ->willReturn($this->createInvalidCredentialRecordValidator());

        $this->expectException(LogicException::class);
        $this->expectExceptionMessage('Passkey assertion validator returned invalid record.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }

    public function testVerifyAssertionWrapsValidatorFailure(): void
    {
        $response = $this->createMock(AuthenticatorAssertionResponse::class);
        $validator = $this->createMock(AuthenticatorAssertionResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCredentialRecord')
            ->willReturn($this->createCredentialRecord($this->faker->sha256()));
        $this->jsonTransformer->method('decodeRequestOptions')
            ->willReturn($this->createRequestOptions());
        $this->webauthnFactory->method('createAssertionValidator')->willReturn($validator);
        $validator->method('check')->willThrowException(new RuntimeException('Invalid signature.'));

        $this->expectException(UnauthorizedHttpException::class);
        $this->expectExceptionMessage('Invalid passkey credential.');

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }
}
