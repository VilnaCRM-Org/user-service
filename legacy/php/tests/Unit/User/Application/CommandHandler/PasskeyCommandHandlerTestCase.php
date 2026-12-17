<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\EventIdFactoryInterface;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Application\Factory\PasskeyUserFactory;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Collection\UserCollection;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\Event\UserRegisteredEventFactory;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\PasskeyChallengeRepositoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

abstract class PasskeyCommandHandlerTestCase extends UnitTestCase
{
    protected UserRepositoryInterface&MockObject $userRepository;
    protected PasskeyCredentialRepositoryInterface&MockObject $credentialRepository;
    protected PasskeyChallengeRepositoryInterface&MockObject $challengeRepository;
    protected PasskeyCredentialValidatorInterface&MockObject $credentialValidator;
    protected IssuedSessionFactoryInterface&MockObject $sessionFactory;
    protected PasswordHasherInterface&MockObject $passwordHasher;
    protected IdFactoryInterface&MockObject $idFactory;
    protected EventBusInterface&MockObject $eventBus;
    protected EventIdFactoryInterface&MockObject $eventIdFactory;
    protected SignInPublisherInterface&MockObject $signInPublisher;
    protected PasskeyCommandHandlerTestObjects $objects;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->userRepository->method('findByEmailCaseInsensitive')
            ->willReturn(new UserCollection());
        $this->credentialRepository = $this->createMock(
            PasskeyCredentialRepositoryInterface::class
        );
        $this->challengeRepository = $this->createMock(PasskeyChallengeRepositoryInterface::class);
        $this->credentialValidator = $this->createMock(PasskeyCredentialValidatorInterface::class);
        $this->sessionFactory = $this->createMock(IssuedSessionFactoryInterface::class);
        $this->passwordHasher = $this->createMock(PasswordHasherInterface::class);
        $this->idFactory = $this->createMock(IdFactoryInterface::class);
        $this->eventBus = $this->createMock(EventBusInterface::class);
        $this->eventIdFactory = $this->createMock(EventIdFactoryInterface::class);
        $this->signInPublisher = $this->createMock(SignInPublisherInterface::class);
        $this->objects = new PasskeyCommandHandlerTestObjects($this->faker);
    }

    protected function expectClaimedChallenge(PasskeyChallenge $challenge): void
    {
        if ($challenge->getPurpose() === PasskeyChallenge::PURPOSE_REGISTRATION) {
            $this->expectClaimedRegistrationChallenge($challenge);

            return;
        }

        $this->challengeRepository->expects($this->once())
            ->method('claimActive')
            ->with(
                $this->objects->token('challengeId'),
                $challenge->getPurpose(),
                self::isInstanceOf(DateTimeImmutable::class)
            )
            ->willReturnCallback(static function (
                string $id,
                string $purpose,
                DateTimeImmutable $consumedAt
            ) use ($challenge): PasskeyChallenge {
                $challenge->consume($consumedAt);

                return $challenge;
            });
    }

    protected function expectClaimedRegistrationChallenge(PasskeyChallenge $challenge): void
    {
        $this->challengeRepository->expects($this->once())
            ->method('claimActiveForUser')
            ->with(
                $this->objects->token('challengeId'),
                PasskeyChallenge::PURPOSE_REGISTRATION,
                $challenge->getUserId(),
                self::isInstanceOf(DateTimeImmutable::class)
            )
            ->willReturnCallback(static function (
                string $id,
                string $purpose,
                string $userId,
                DateTimeImmutable $consumedAt
            ) use ($challenge): PasskeyChallenge {
                $challenge->consume($consumedAt);

                return $challenge;
            });
    }

    protected function expectPasskeyId(): void
    {
        $this->idFactory->expects($this->once())
            ->method('create')
            ->willReturn($this->objects->credential('passkeyId'));
    }

    protected function createUserFactory(): PasskeyUserFactory
    {
        return new PasskeyUserFactory(
            $this->passwordHasher,
            new UserFactory(),
            new UuidTransformer(new SharedUuidFactory()),
            $this->eventIdFactory,
            new UserRegisteredEventFactory()
        );
    }

    protected function expectUserLookup(User $user): void
    {
        $this->userRepository->expects($this->once())
            ->method('findById')
            ->with($user->getId())
            ->willReturn($user);
    }
}
