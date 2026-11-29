<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Validator;

use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Infrastructure\Converter\PasskeyJsonConverterInterface;
use App\User\Infrastructure\Factory\PasskeyWebauthnFactoryInterface;
use App\User\Infrastructure\Resolver\PasskeyCredentialResponseResolver;
use LogicException;

/**
 * @psalm-api
 */
final readonly class PasskeyAttestationCredentialRecordValidator
{
    public function __construct(
        private PasskeyJsonConverterInterface $jsonConverter,
        private PasskeyWebauthnFactoryInterface $webauthnFactory,
        private PasskeyConfiguration $configuration,
        private PasskeyCredentialResponseResolver $responseResolver
    ) {
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    public function verify(PasskeyChallenge $challenge, array $credential): object
    {
        $publicKeyCredential = $this->jsonConverter->decodeCredential($credential);

        return $this->checkCredentialRecord(
            $this->webauthnFactory->createAttestationValidator(),
            $this->responseResolver->resolveAttestation($publicKeyCredential),
            $this->jsonConverter->decodeCreationOptions($challenge->getOptions())
        );
    }

    private function checkCredentialRecord(
        object $validator,
        object $response,
        object $options
    ): object {
        $check = [$validator, 'check'];
        if (!is_callable($check)) {
            throw new LogicException('Passkey attestation validator is invalid.');
        }

        $credentialRecord = $check($response, $options, $this->configuration->getRpId());
        if (!is_object($credentialRecord)) {
            throw new LogicException('Passkey attestation validator returned invalid record.');
        }

        return $credentialRecord;
    }
}
