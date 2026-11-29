<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Resolver;

use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Webauthn\AuthenticatorAssertionResponse;
use Webauthn\AuthenticatorAttestationResponse;
use Webauthn\PublicKeyCredential;

final readonly class PasskeyCredentialResponseResolver
{
    public function resolveAttestation(
        PublicKeyCredential $credential
    ): AuthenticatorAttestationResponse {
        $response = $credential->response;

        if (!$response instanceof AuthenticatorAttestationResponse) {
            throw new BadRequestHttpException('Passkey attestation response is required.');
        }

        return $response;
    }

    public function resolveAssertion(
        PublicKeyCredential $credential
    ): AuthenticatorAssertionResponse {
        $response = $credential->response;

        if (!$response instanceof AuthenticatorAssertionResponse) {
            throw new BadRequestHttpException('Passkey assertion response is required.');
        }

        return $response;
    }
}
