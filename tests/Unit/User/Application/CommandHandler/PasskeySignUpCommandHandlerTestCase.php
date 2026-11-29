<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\User\Application\DTO\VerifiedPasskeyCredential;
use App\User\Application\Factory\PasskeyAuthenticationResultFactory;
use App\User\Domain\Entity\PasskeyChallenge;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;

abstract class PasskeySignUpCommandHandlerTestCase extends PasskeyCommandHandlerTestCase
{
    protected LoggerInterface&MockObject $logger;
    /**
     * @var array{id: string}
     */
    protected array $credentialPayload;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->logger = $this->createMock(LoggerInterface::class);
        $this->credentialPayload = ['id' => $this->objects->credential('rawCredentialId')];
    }

    protected function support(): PasskeyRegistrationCommandHandlerTestSupport
    {
        return new PasskeyRegistrationCommandHandlerTestSupport(
            $this->userRepository,
            $this->credentialRepository,
            $this->challengeRepository,
            $this->credentialValidator,
            new PasskeyRegistrationCommandHandlerFactories(
                new PasskeyAuthenticationResultFactory($this->sessionFactory),
                $this->createUserFactory(),
                $this->logger
            ),
            $this->idFactory,
            $this->eventBus,
            $this->signInPublisher,
            $this->objects
        );
    }

    /**
     * @param array<string, scalar|array|null> $credentialPayload
     */
    protected function expectCredentialVerification(
        PasskeyChallenge $challenge,
        array $credentialPayload
    ): void {
        $this->credentialValidator->expects($this->once())
            ->method('verifyAttestation')
            ->with($challenge, $credentialPayload)
            ->willReturn(new VerifiedPasskeyCredential(
                $this->objects->credential('credentialId'),
                $this->objects->credential('credentialRecord')
            ));
    }
}
