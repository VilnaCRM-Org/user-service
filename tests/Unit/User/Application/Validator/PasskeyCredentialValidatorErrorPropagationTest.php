<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\User\Domain\Entity\PasskeyChallenge;
use TypeError;
use Webauthn\AuthenticatorAssertionResponse;
use Webauthn\AuthenticatorAssertionResponseValidator;
use Webauthn\AuthenticatorAttestationResponse;
use Webauthn\AuthenticatorAttestationResponseValidator;

final class PasskeyCredentialValidatorErrorPropagationTest extends PasskeyCredentialValidatorTestCase
{
    public function testExtractCredentialIdLetsPhpErrorsEscape(): void
    {
        $this->jsonTransformer->expects($this->once())
            ->method('decodeCredential')
            ->willThrowException(new TypeError('Programming error.'));

        $this->expectException(TypeError::class);

        $this->createValidator()->extractCredentialId(['id' => 'payload']);
    }

    public function testVerifyAttestationLetsPhpErrorsEscape(): void
    {
        $response = $this->createMock(AuthenticatorAttestationResponse::class);
        $validator = $this->createMock(AuthenticatorAttestationResponseValidator::class);

        $this->jsonTransformer->method('decodeCredential')
            ->willReturn($this->createPublicKeyCredential($response));
        $this->jsonTransformer->method('decodeCreationOptions')
            ->willReturn($this->createCreationOptions());
        $this->webauthnFactory->method('createAttestationValidator')->willReturn($validator);
        $validator->method('check')->willThrowException(new TypeError('Programming error.'));

        $this->expectException(TypeError::class);

        $this->createValidator()->verifyAttestation(
            $this->createChallenge(PasskeyChallenge::PURPOSE_SIGNUP),
            ['id' => 'payload']
        );
    }

    public function testVerifyAssertionLetsPhpErrorsEscape(): void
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
        $validator->method('check')->willThrowException(new TypeError('Programming error.'));

        $this->expectException(TypeError::class);

        $this->createValidator()->verifyAssertion(
            $this->createChallenge(PasskeyChallenge::PURPOSE_AUTHENTICATION),
            ['id' => 'payload'],
            $this->createStoredCredential()
        );
    }
}
