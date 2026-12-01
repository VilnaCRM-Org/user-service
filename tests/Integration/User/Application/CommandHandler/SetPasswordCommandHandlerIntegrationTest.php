<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\CommandHandler;

use App\Shared\Domain\Factory\UuidFactoryInterface;
use App\Tests\Integration\User\UserIntegrationTestCase;
use App\User\Application\Command\SetPasswordCommand;
use App\User\Application\CommandHandler\SetPasswordCommandHandler;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\PasswordAlreadySetException;
use App\User\Domain\Factory\UserFactoryInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
use Symfony\Component\PasswordHasher\Hasher\PasswordHasherFactoryInterface;
use Symfony\Component\Uid\Factory\UlidFactory;

final class SetPasswordCommandHandlerIntegrationTest extends UserIntegrationTestCase
{
    private UserRepositoryInterface $userRepository;
    private AuthSessionRepositoryInterface $sessions;
    private UlidFactory $ulidFactory;
    private SetPasswordCommandHandler $handler;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->userRepository = $this->container->get(UserRepositoryInterface::class);
        $this->sessions = $this->container->get(AuthSessionRepositoryInterface::class);
        $this->ulidFactory = $this->container->get(UlidFactory::class);
        $this->handler = $this->container->get(SetPasswordCommandHandler::class);
    }

    public function testSocialOnlyAccountSetsAPasswordOnceAndOtherSessionsAreRevoked(): void
    {
        $user = $this->createSocialOnlyUser();
        $currentSessionId = $this->saveSession($user, '-1 minute');
        $otherSessionId = $this->saveSession($user, '-2 minutes');

        $this->handler->__invoke(
            new SetPasswordCommand($user, 'Chosen1password', $currentSessionId)
        );

        $stored = $this->userRepository->findById($user->getId());
        $hasher = $this->container->get(PasswordHasherFactoryInterface::class)
            ->getPasswordHasher(User::class);
        $this->assertTrue($stored->hasPassword());
        $this->assertTrue($hasher->verify($stored->getPassword(), 'Chosen1password'));
        $this->assertTrue($this->sessions->findById($otherSessionId)->isRevoked());
        $this->assertFalse($this->sessions->findById($currentSessionId)->isRevoked());

        $this->expectException(PasswordAlreadySetException::class);
        $this->handler->__invoke(
            new SetPasswordCommand($stored, 'Another1password', $currentSessionId)
        );
    }

    public function testStaleSignInIsRejected(): void
    {
        $user = $this->createSocialOnlyUser();
        $staleSessionId = $this->saveSession($user, '-10 minutes');

        try {
            $this->handler->__invoke(
                new SetPasswordCommand($user, 'Chosen1password', $staleSessionId)
            );
            $this->fail('Expected AccessDeniedHttpException.');
        } catch (AccessDeniedHttpException $e) {
            $this->assertSame('Re-authentication required.', $e->getMessage());
            $this->assertFalse($this->userRepository->findById($user->getId())->hasPassword());
        }
    }

    private function createSocialOnlyUser(): User
    {
        $user = $this->container->get(UserFactoryInterface::class)->create(
            $this->faker->unique()->email(),
            'AB',
            $this->faker->sha256(),
            $this->container->get(UuidFactoryInterface::class)->create($this->faker->uuid())
        );
        $user->markPasswordAsUnknown();
        $this->userRepository->save($user);

        return $user;
    }

    private function saveSession(User $user, string $createdAt): string
    {
        $id = (string) $this->ulidFactory->create();
        $created = new DateTimeImmutable($createdAt);
        $this->sessions->save(new AuthSession(
            $id,
            $user->getId(),
            '127.0.0.1',
            'Test Agent',
            $created,
            new DateTimeImmutable('+1 hour'),
            false
        ));

        return $id;
    }
}
