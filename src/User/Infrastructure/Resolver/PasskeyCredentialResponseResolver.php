<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Resolver;

use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Webauthn\AuthenticatorAssertionResponse;
use Webauthn\AuthenticatorAttestationResponse;

final readonly class PasskeyCredentialResponseResolver
{
    public function resolveAttestation(object $credential): object
    {
        $response = $this->resolveResponse($credential);

        if (!is_a($response, AuthenticatorAttestationResponse::class)) {
            throw new BadRequestHttpException('Passkey attestation response is required.');
        }

        return $response;
    }

    public function resolveAssertion(object $credential): object
    {
        $response = $this->resolveResponse($credential);

        if (!is_a($response, AuthenticatorAssertionResponse::class)) {
            throw new BadRequestHttpException('Passkey assertion response is required.');
        }

        return $response;
    }

    private function resolveResponse(object $credential): object
    {
        $response = $credential->response ?? null;

        if (!is_object($response)) {
            throw new BadRequestHttpException('Invalid passkey credential response.');
        }

        return $response;
    }
}
