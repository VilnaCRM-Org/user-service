<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\CommandHandler;

use App\OAuth\Application\Collection\OAuthProviderCollection;
use App\OAuth\Application\Command\InitiateOAuthCommand;
use App\OAuth\Application\Command\StartSocialLinkCommand;
use App\OAuth\Application\CommandHandler\StartSocialLinkCommandHandler;
use App\OAuth\Application\DTO\InitiateOAuthResponse;
use App\OAuth\Application\Provider\OAuthProviderInterface;
use App\OAuth\Application\Provider\OAuthProviderRegistry;
use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\UnsupportedProviderException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Application\Validator\TwoFactorCodeValidatorInterface;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\UserNotFoundException;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

final class StartSocialLinkCommandHandlerTest extends UnitTestCase
{
    private OAuthProviderInterface&MockObject $oAuthProvider;
    private SocialIdentityRepositoryInterface&MockObject $identities;
    private AuthSessionRepositoryInterface&MockObject $sessions;
    private CommandBusInterface&MockObject $commandBus;
    private UserRepositoryInterface&MockObject $users;
    private TwoFactorCodeValidatorInterface&MockObject $twoFactor;
    private User $user;
    private string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->oAuthProvider = $this->createMock(OAuthProviderInterface::class);
        $this->oAuthProvider->method('getProvider')
            ->willReturn(OAuthProvider::fromString('github'));
        $this->identities = $this->createMock(SocialIdentityRepositoryInterface::class);
        $this->sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->users = $this->createMock(UserRepositoryInterface::class);
        $this->twoFactor = $this->createMock(TwoFactorCodeValidatorInterface::class);
        $this->userId = $this->faker->uuid();
        $this->user = new User(
            $this->faker->safeEmail(),
            $this->faker->lexify('??'),
            $this->faker->sha256(),
            (new UuidTransformer(new UuidFactory()))
                ->transformFromString($this->userId),
        );
        $this->users->method('findById')->with($this->userId)->willReturn($this->user);
    }

    public function testStartsTheFlowBoundToTheAuthenticatedUser(): void
    {
        $userId = $this->userId;
        $command = new StartSocialLinkCommand(
            'github',
            'https://api.example.test/api/auth/social/github/callback',
            $userId,
            'session-id',
        );
        $response = $this->createResponse();
        $this->arrangeRecentSession();
        $this->identities->expects($this->once())
            ->method('findByUserIdAndProvider')
            ->with($userId, new OAuthProvider('github'))
            ->willReturn(null);
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback($this->isLinkInitiation($command)))
            ->willReturnCallback($this->respondWith($response));

        $this->createHandler()->__invoke($command);

        $this->assertSame($response, $command->getResponse());
    }

    public function testRejectsWhenTheUserAlreadyHasTheProvider(): void
    {
        $this->arrangeRecentSession();
        $this->identities->method('findByUserIdAndProvider')
            ->willReturn(new SocialIdentity(
                $this->faker->uuid(),
                OAuthProvider::fromString('github'),
                $this->faker->numerify('######'),
                $this->faker->uuid(),
                new DateTimeImmutable(),
            ));
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(ProviderAlreadyLinkedException::class);

        $this->createHandler()->__invoke($this->createCommand());
    }

    public function testRequiresRecentAuthenticationBeforeAnythingElse(): void
    {
        $this->sessions->method('findById')->willReturn(null);
        $this->identities->expects($this->never())->method('findByUserIdAndProvider');
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(AccessDeniedHttpException::class);

        $this->createHandler()->__invoke($this->createCommand());
    }

    public function testRequiresTheSecondFactorWhenItIsEnabled(): void
    {
        $this->arrangeRecentSession();
        $this->user->setTwoFactorEnabled(true);
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(AccessDeniedHttpException::class);

        $this->createHandler()->__invoke($this->createCommand());
    }

    public function testVerifiesTheSecondFactorCodeWhenItIsEnabled(): void
    {
        $this->arrangeRecentSession();
        $this->user->setTwoFactorEnabled(true);
        $this->twoFactor->expects($this->once())
            ->method('verifyAndConsumeOrFail')
            ->with($this->user, '123456');
        $command = new StartSocialLinkCommand(
            'github',
            'https://api.example.test/callback',
            $this->userId,
            'session-id',
            '123456',
        );
        $response = $this->createResponse();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback($this->isLinkInitiation($command)))
            ->willReturnCallback($this->respondWith($response));

        $this->createHandler()->__invoke($command);
    }

    public function testAnAlreadyLinkedProviderNeverConsumesTheSecondFactorCode(): void
    {
        $this->arrangeRecentSession();
        $this->user->setTwoFactorEnabled(true);
        $this->identities->method('findByUserIdAndProvider')
            ->willReturn(new SocialIdentity(
                $this->faker->uuid(),
                OAuthProvider::fromString('github'),
                $this->faker->numerify('######'),
                $this->userId,
                new DateTimeImmutable(),
            ));
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');

        $this->expectException(ProviderAlreadyLinkedException::class);

        $this->createHandler()->__invoke(new StartSocialLinkCommand(
            'github',
            'https://api.example.test/callback',
            $this->userId,
            'session-id',
            '123456',
        ));
    }

    public function testAnUnsupportedProviderNeverConsumesTheSecondFactorCode(): void
    {
        $this->arrangeRecentSession();
        $this->user->setTwoFactorEnabled(true);
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');

        $this->expectException(UnsupportedProviderException::class);

        $this->createHandler()->__invoke(new StartSocialLinkCommand(
            'myspace',
            'https://api.example.test/callback',
            $this->userId,
            'session-id',
            '123456',
        ));
    }

    public function testFailsWhenTheUserDoesNotExist(): void
    {
        $users = $this->createMock(UserRepositoryInterface::class);
        $users->method('findById')->willReturn(null);
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(UserNotFoundException::class);

        $this->createHandler($users)->__invoke($this->createCommand());
    }

    public function testRejectsUnsupportedProvider(): void
    {
        $this->arrangeRecentSession();
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(UnsupportedProviderException::class);

        $this->createHandler()->__invoke(new StartSocialLinkCommand(
            'myspace',
            'https://api.example.test/callback',
            $this->userId,
            'session-id',
        ));
    }

    private function respondWith(InitiateOAuthResponse $response): \Closure
    {
        return static function (InitiateOAuthCommand $initiate) use ($response): void {
            $initiate->setResponse($response);
        };
    }

    private function isLinkInitiation(StartSocialLinkCommand $command): \Closure
    {
        return static function (InitiateOAuthCommand $initiate) use ($command): bool {
            return $initiate->provider === $command->provider
                && $initiate->redirectUri === $command->redirectUri
                && $initiate->linkUserId === $command->userId
                && $initiate->linkSessionId === $command->sessionId;
        };
    }

    private function createResponse(): InitiateOAuthResponse
    {
        return new InitiateOAuthResponse(
            $this->faker->url(),
            $this->faker->sha256(),
            $this->faker->sha256(),
        );
    }

    private function createCommand(): StartSocialLinkCommand
    {
        return new StartSocialLinkCommand(
            'github',
            'https://api.example.test/callback',
            $this->userId,
            'session-id',
        );
    }

    private function arrangeRecentSession(): void
    {
        $this->sessions->method('findById')->with('session-id')->willReturn(
            new AuthSession(
                'session-id',
                $this->userId,
                '127.0.0.1',
                'agent',
                new DateTimeImmutable(),
                new DateTimeImmutable('+1 day'),
                false,
            )
        );
    }

    private function createHandler(
        ?UserRepositoryInterface $users = null,
    ): StartSocialLinkCommandHandler {
        $clock = $this->createMock(CurrentTimestampProviderInterface::class);
        $clock->method('currentTimestamp')->willReturn(time());

        return new StartSocialLinkCommandHandler(
            new OAuthProviderRegistry(new OAuthProviderCollection($this->oAuthProvider)),
            $this->identities,
            new StepUpAuthenticationValidator($this->sessions, $clock, $this->twoFactor),
            $users ?? $this->users,
            $this->commandBus,
        );
    }
}
