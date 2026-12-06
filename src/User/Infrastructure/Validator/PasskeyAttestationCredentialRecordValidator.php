<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Validator;

use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Infrastructure\Converter\PasskeyJsonConverterInterface;
use App\User\Infrastructure\Factory\PasskeyWebauthnFactoryInterface;
use App\User\Infrastructure\Resolver\PasskeyCredentialResponseResolver;
use Webauthn\CredentialRecord;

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
    public function verify(PasskeyChallenge $challenge, array $credential): CredentialRecord
    {
        $publicKeyCredential = $this->jsonConverter->decodeCredential($credential);

        return $this->webauthnFactory->createAttestationValidator()->check(
            $this->responseResolver->resolveAttestation($publicKeyCredential),
            $this->jsonConverter->decodeCreationOptions($challenge->getOptions()),
            $this->configuration->getRpId()
        );
    }
}
