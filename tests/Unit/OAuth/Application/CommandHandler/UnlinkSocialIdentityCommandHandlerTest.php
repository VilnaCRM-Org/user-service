<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Command\UnlinkSocialIdentityCommand;
use App\OAuth\Application\CommandHandler\UnlinkSocialIdentityCommandHandler;
use App\OAuth\Application\Factory\OAuthProviderFactory;
use App\OAuth\Application\Service\SocialIdentityUnlinker;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\OAuth\Infrastructure\Publisher\OAuthPublisherInterface;
use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Application\Validator\TwoFactorCodeValidatorInterface;
use App\User\Domain\Collection\PasskeyCredentialCollection;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\UserNotFoundException;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

final class UnlinkSocialIdentityCommandHandlerTest extends UnitTestCase
{
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private UserRepositoryInterface&MockObject $users;
    private OAuthPublisherInterface&MockObject $publisher;
    private TwoFactorCodeValidatorInterface&MockObject $twoFactor;
    private PasskeyCredentialRepositoryInterface&MockObject $passkeys;
    private PasskeyCredentialCollection $userPasskeys;
    private string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $this->publisher = $this->createMock(OAuthPublisherInterface::class);
        $this->twoFactor = $this->createMock(TwoFactorCodeValidatorInterface::class);
        $this->userId = $this->faker->uuid();
        $this->userPasskeys = new PasskeyCredentialCollection();
        $this->passkeys = $this->createMock(PasskeyCredentialRepositoryInterface::class);
        $this->passkeys->method('findByUserId')
            ->willReturnCallback(fn (string $userId): PasskeyCredentialCollection => $userId
                === $this->userId ? $this->userPasskeys : new PasskeyCredentialCollection());
    }

    public function testUnlinksAndPublishesTheEventForTheUnlinkedProvider(): void
    {
        $identity = $this->createIdentity();
        $this->users->method('findById')->with($this->userId)->willReturn($this->createUser(true));
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->expects($this->once())
            ->method('removeAndRecordUnlink')
            ->with($identity, $this->isInstanceOf(UnlinkedSocialIdentity::class));
        $this->publisher->expects($this->once())
            ->method('publishSocialIdentityUnlinked')
            ->with($this->userId, 'github', 'session-id');

        $this->createHandler($this->recentSessions())->__invoke($this->createCommand());
    }

    public function testAnIdentityRemovedDuringTheSecondFactorIsNotUnlinkedTwice(): void
    {
        $identity = $this->createIdentity();
        $user = $this->createUser(true);
        $user->setTwoFactorEnabled(true);
        $this->users->method('findById')->willReturn($user);
        $this->identities->expects($this->exactly(2))
            ->method('findByUserIdAndProvider')
            ->willReturnOnConsecutiveCalls($identity, null);
        $this->twoFactor->expects($this->once())->method('verifyAndConsumeOrFail');
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');
        $this->publisher->expects($this->never())->method('publishSocialIdentityUnlinked');

        $this->expectException(SocialIdentityNotFoundException::class);

        $this->createHandler($this->recentSessions())->__invoke(
            new UnlinkSocialIdentityCommand('github', $this->userId, 'session-id', '123456')
        );
    }

    public function testRefusesTheLastWayToSignInOfAnAccountWithoutAKnownPassword(): void
    {
        $identity = $this->createIdentity();
        $this->users->method('findById')->willReturn($this->createUser(false));
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturn([$identity]);
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');
        $this->identities->expects($this->never())->method('delete');
        $this->publisher->expects($this->never())->method('publishSocialIdentityUnlinked');

        $this->expectException(LastSignInMethodException::class);

        $this->createHandler($this->recentSessions())->__invoke($this->createCommand());
    }

    public function testAPasskeyIsAnotherWayToSignInForAnAccountWithoutAPassword(): void
    {
        $identity = $this->createIdentity();
        $this->userPasskeys = new PasskeyCredentialCollection(new PasskeyCredential(
            $this->faker->uuid(),
            $this->userId,
            'credential-id',
            'credential-record',
            'Laptop',
            new DateTimeImmutable(),
        ));
        $this->users->method('findById')->willReturn($this->createUser(false));
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->expects($this->never())->method('findByUserId');
        $this->identities->expects($this->once())->method('removeAndRecordUnlink');
        $this->publisher->expects($this->once())->method('publishSocialIdentityUnlinked');

        $this->createHandler($this->recentSessions())->__invoke($this->createCommand());
    }

    public function testAnAccountWithAnUnknownPasswordStateIsTreatedAsHavingNoPassword(): void
    {
        $identity = $this->createIdentity();
        $user = $this->createUser(true);
        (new \ReflectionProperty(User::class, 'hasPassword'))->setValue($user, null);
        $this->users->method('findById')->willReturn($user);
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturn([$identity]);
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');
        $this->identities->expects($this->never())->method('delete');

        $this->expectException(LastSignInMethodException::class);

        $this->createHandler($this->recentSessions())->__invoke($this->createCommand());
    }

    public function testRefusesAProviderThatIsNotLinked(): void
    {
        $this->users->method('findById')->willReturn($this->createUser(true));
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->identities->expects($this->never())->method('delete');
        $this->publisher->expects($this->never())->method('publishSocialIdentityUnlinked');

        $this->expectException(SocialIdentityNotFoundException::class);

        $this->createHandler($this->recentSessions())->__invoke($this->createCommand());
    }

    public function testARefusedUnlinkNeverConsumesTheSecondFactorCode(): void
    {
        $user = $this->createUser(true);
        $user->setTwoFactorEnabled(true);
        $this->users->method('findById')->willReturn($user);
        $this->identities->method('findByUserIdAndProvider')->willReturn(null);
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');
        $this->identities->expects($this->never())->method('delete');

        $this->expectException(SocialIdentityNotFoundException::class);

        $this->createHandler($this->recentSessions())->__invoke(
            new UnlinkSocialIdentityCommand('github', $this->userId, 'session-id', '123456')
        );
    }

    public function testTheLastSignInGuardNeverConsumesTheSecondFactorCode(): void
    {
        $identity = $this->createIdentity();
        $user = $this->createUser(false);
        $user->setTwoFactorEnabled(true);
        $this->users->method('findById')->willReturn($user);
        $this->identities->method('findByUserIdAndProvider')->willReturn($identity);
        $this->identities->method('findByUserId')->willReturn([$identity]);
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');
        $this->identities->expects($this->never())->method('delete');

        $this->expectException(LastSignInMethodException::class);

        $this->createHandler($this->recentSessions())->__invoke(
            new UnlinkSocialIdentityCommand('github', $this->userId, 'session-id', '123456')
        );
    }

    public function testFailsWhenTheUserDoesNotExist(): void
    {
        $this->users->method('findById')->willReturn(null);
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');
        $this->identities->expects($this->never())->method('delete');
        $this->publisher->expects($this->never())->method('publishSocialIdentityUnlinked');

        $this->expectException(UserNotFoundException::class);

        $this->createHandler($this->recentSessions())->__invoke($this->createCommand());
    }

    public function testRequiresRecentAuthenticationBeforeAnythingElse(): void
    {
        $sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $sessions->method('findById')->willReturn(null);
        $this->users->method('findById')->willReturn($this->createUser(true));
        $this->identities->method('findByUserIdAndProvider')
            ->willReturn($this->createIdentity());
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');
        $this->identities->expects($this->never())->method('delete');

        $this->expectException(AccessDeniedHttpException::class);

        $this->createHandler($sessions)->__invoke($this->createCommand());
    }

    public function testRequiresTheSecondFactorWhenItIsEnabled(): void
    {
        $user = $this->createUser(true);
        $user->setTwoFactorEnabled(true);
        $this->users->method('findById')->willReturn($user);
        $this->identities->method('findByUserIdAndProvider')
            ->willReturn($this->createIdentity());
        $this->identities->expects($this->never())->method('removeAndRecordUnlink');
        $this->identities->expects($this->never())->method('delete');
        $this->publisher->expects($this->never())->method('publishSocialIdentityUnlinked');

        $this->expectException(AccessDeniedHttpException::class);

        $this->createHandler($this->recentSessions())->__invoke($this->createCommand());
    }

    public function testVerifiesTheSecondFactorCodeWhenItIsEnabled(): void
    {
        $user = $this->createUser(true);
        $user->setTwoFactorEnabled(true);
        $this->users->method('findById')->willReturn($user);
        $this->identities->method('findByUserIdAndProvider')
            ->willReturn($this->createIdentity());
        $this->twoFactor->expects($this->once())
            ->method('verifyAndConsumeOrFail')
            ->with($user, '123456');
        $this->publisher->expects($this->once())
            ->method('publishSocialIdentityUnlinked');

        $this->createHandler($this->recentSessions())->__invoke(
            new UnlinkSocialIdentityCommand('github', $this->userId, 'session-id', '123456')
        );
    }

    private function createCommand(): UnlinkSocialIdentityCommand
    {
        return new UnlinkSocialIdentityCommand('github', $this->userId, 'session-id');
    }

    private function createIdentity(): SocialIdentity
    {
        return new SocialIdentity(
            $this->faker->uuid(),
            new OAuthProvider('github'),
            'gh-42',
            $this->userId,
            new DateTimeImmutable(),
        );
    }

    private function createUser(bool $hasPassword): User
    {
        $user = new User(
            $this->faker->safeEmail(),
            $this->faker->lexify('??'),
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->userId),
        );
        $user->setHasPassword($hasPassword);

        return $user;
    }

    private function recentSessions(): AuthSessionRepositoryInterface
    {
        $sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $sessions->method('findById')->willReturn(new AuthSession(
            'session-id',
            $this->userId,
            '127.0.0.1',
            'agent',
            new DateTimeImmutable(),
            new DateTimeImmutable('+1 day'),
            false,
        ));

        return $sessions;
    }

    private function createHandler(
        AuthSessionRepositoryInterface $sessions,
    ): UnlinkSocialIdentityCommandHandler {
        $idFactory = $this->createMock(IdFactoryInterface::class);
        $idFactory->method('create')->willReturn($this->faker->uuid());
        $clock = $this->createMock(CurrentTimestampProviderInterface::class);
        $clock->method('currentTimestamp')->willReturn(time());

        return new UnlinkSocialIdentityCommandHandler(
            new SocialIdentityUnlinker(
                $this->identities,
                $idFactory,
                new OAuthProviderFactory(),
            ),
            $this->users,
            new StepUpAuthenticationValidator($sessions, $clock, $this->twoFactor),
            $this->publisher,
            $this->passkeys,
        );
    }
}
