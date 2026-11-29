<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Factory;

use App\User\Application\DTO\PasskeyConfiguration;
use Symfony\Component\Serializer\SerializerInterface;
use Webauthn\AttestationStatement\AttestationStatementSupportManager;
use Webauthn\AttestationStatement\NoneAttestationStatementSupport;
use Webauthn\AuthenticatorAssertionResponseValidator;
use Webauthn\AuthenticatorAttestationResponseValidator;
use Webauthn\CeremonyStep\CeremonyStepManagerFactory;
use Webauthn\Denormalizer\WebauthnSerializerFactory;

final readonly class PasskeyWebauthnFactory implements PasskeyWebauthnFactoryInterface
{
    public function __construct(private PasskeyConfiguration $configuration)
    {
    }

    #[\Override]
    public function createSerializer(): SerializerInterface
    {
        return (new WebauthnSerializerFactory(
            new AttestationStatementSupportManager([new NoneAttestationStatementSupport()])
        ))->create();
    }

    #[\Override]
    public function createAttestationValidator(): AuthenticatorAttestationResponseValidator
    {
        return new AuthenticatorAttestationResponseValidator(
            $this->createCeremonyFactory()->creationCeremony()
        );
    }

    #[\Override]
    public function createAssertionValidator(): AuthenticatorAssertionResponseValidator
    {
        return new AuthenticatorAssertionResponseValidator(
            $this->createCeremonyFactory()->requestCeremony()
        );
    }

    private function createCeremonyFactory(): CeremonyStepManagerFactory
    {
        $factory = new CeremonyStepManagerFactory();
        $factory->setAllowedOrigins($this->configuration->getAllowedOrigins());

        return $factory;
    }
}
