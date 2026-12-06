<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Factory;

use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Application\DTO\PasskeyPublicKeyOptions;
use App\User\Application\Factory\PasskeyPublicKeyOptionsFactoryInterface;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Converter\PasskeyJsonConverterInterface;
use Webauthn\AuthenticatorSelectionCriteria;
use Webauthn\PublicKeyCredentialCreationOptions;
use Webauthn\PublicKeyCredentialOptions;
use Webauthn\PublicKeyCredentialParameters;
use Webauthn\PublicKeyCredentialRequestOptions;
use Webauthn\PublicKeyCredentialRpEntity;
use Webauthn\PublicKeyCredentialUserEntity;

final readonly class PasskeyPublicKeyOptionsFactory implements
    PasskeyPublicKeyOptionsFactoryInterface
{
    private const ATTESTATION_NONE = 'none';
    private const COSE_ALGORITHM_ES256 = -7;
    private const COSE_ALGORITHM_RS256 = -257;
    private const CREDENTIAL_TYPE_PUBLIC_KEY = 'public-key';
    private const RESIDENT_KEY_REQUIRED = 'required';
    private const USER_VERIFICATION_REQUIRED = 'required';

    public function __construct(
        private PasskeyConfiguration $configuration,
        private PasskeyCredentialDescriptorFactory $descriptorFactory,
        private PasskeyJsonConverterInterface $jsonConverter
    ) {
    }

    /**
     * @param iterable<PasskeyCredential> $existingCredentials
     */
    #[\Override]
    public function createRegistrationOptions(
        string $email,
        string $userId,
        string $displayName,
        string $challengeBytes,
        iterable $existingCredentials
    ): PasskeyPublicKeyOptions {
        return $this->convert(new PublicKeyCredentialCreationOptions(
            $this->createRpEntity(),
            new PublicKeyCredentialUserEntity($email, $userId, $displayName),
            $challengeBytes,
            $this->createPublicKeyParameters(),
            $this->createAuthenticatorSelection(),
            self::ATTESTATION_NONE,
            $this->descriptorFactory->createDescriptors($existingCredentials),
            $this->configuration->getTimeoutMilliseconds()
        ));
    }

    /**
     * @param iterable<PasskeyCredential> $existingCredentials
     */
    #[\Override]
    public function createAuthenticationOptions(
        string $challengeBytes,
        iterable $existingCredentials
    ): PasskeyPublicKeyOptions {
        return $this->convert(new PublicKeyCredentialRequestOptions(
            $challengeBytes,
            $this->configuration->getRpId(),
            $this->descriptorFactory->createDescriptors($existingCredentials),
            self::USER_VERIFICATION_REQUIRED,
            $this->configuration->getTimeoutMilliseconds()
        ));
    }

    private function convert(PublicKeyCredentialOptions $options): PasskeyPublicKeyOptions
    {
        return new PasskeyPublicKeyOptions(
            $this->jsonConverter->encodeOptions($options),
            $this->jsonConverter->optionsToArray($options)
        );
    }

    /**
     * @return list<PublicKeyCredentialParameters>
     */
    private function createPublicKeyParameters(): array
    {
        return [
            new PublicKeyCredentialParameters(
                self::CREDENTIAL_TYPE_PUBLIC_KEY,
                self::COSE_ALGORITHM_ES256
            ),
            new PublicKeyCredentialParameters(
                self::CREDENTIAL_TYPE_PUBLIC_KEY,
                self::COSE_ALGORITHM_RS256
            ),
        ];
    }

    private function createRpEntity(): PublicKeyCredentialRpEntity
    {
        return new PublicKeyCredentialRpEntity(
            $this->configuration->getRpName(),
            $this->configuration->getRpId()
        );
    }

    private function createAuthenticatorSelection(): AuthenticatorSelectionCriteria
    {
        return new AuthenticatorSelectionCriteria(
            null,
            self::USER_VERIFICATION_REQUIRED,
            self::RESIDENT_KEY_REQUIRED
        );
    }
}
