<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\RefreshTokenCommand;
use App\User\Application\CommandHandler\RefreshTokenCommandHandler;
use App\User\Application\DTO\RefreshTokenCommandResponse;
use App\User\Application\Factory\AccessTokenFactoryInterface;
use App\User\Application\Factory\AuthTokenFactoryInterface;
use App\User\Application\Service\RefreshTokenContextResolver;
use App\User\Application\Service\RefreshTokenIssuer;
use App\User\Application\Service\RefreshTokenTheftDetector;
use App\User\Domain\Entity\AuthRefreshToken;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\AuthRefreshTokenRepositoryInterface;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Publisher\RefreshTokenPublisherInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;
use Symfony\Component\Uid\Ulid;

abstract class RefreshTokenCommandHandlerTestCase extends UnitTestCase
{
    protected AuthRefreshTokenRepositoryInterface&MockObject $refreshTokenRepository;
    protected AuthSessionRepositoryInterface&MockObject $authSessionRepository;
    protected UserRepositoryInterface&MockObject $userRepository;
    protected AccessTokenFactoryInterface&MockObject $accessTokenFactory;
    protected RefreshTokenPublisherInterface&MockObject $publisher;
    protected AuthTokenFactoryInterface&MockObject $authTokenFactory;
    protected UserFactory $userFactory;
    protected UuidTransformer $uuidTransformer;
    protected string $generatedRefreshToken;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->refreshTokenRepository =
            $this->createMock(AuthRefreshTokenRepositoryInterface::class);
        $this->authSessionRepository =
            $this->createMock(AuthSessionRepositoryInterface::class);
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->accessTokenFactory = $this->createMock(AccessTokenFactoryInterface::class);
        $this->publisher = $this->createMock(RefreshTokenPublisherInterface::class);
        $this->authTokenFactory = $this->createMock(AuthTokenFactoryInterface::class);
        $this->userFactory = new UserFactory();
        $this->uuidTransformer = new UuidTransformer(new SharedUuidFactory());
        $this->generatedRefreshToken = $this->faker->regexify('[A-Za-z0-9_-]{43}');
    }

    protected function expectTokenLookup(
        AuthRefreshToken $token,
        string $plainToken
    ): void {
        $this->refreshTokenRepository
            ->expects($this->once())
            ->method('findByPlainToken')
            ->with($plainToken)
            ->willReturn($token);
    }

    protected function expectConsecutiveTokenLookups(
        string $plainToken,
        AuthRefreshToken $first,
        AuthRefreshToken $second
    ): void {
        $this->refreshTokenRepository
            ->expects($this->exactly(2))
            ->method('findByPlainToken')
            ->with($plainToken)
            ->willReturnOnConsecutiveCalls($first, $second);
    }

    protected function expectSessionLookup(
        AuthSession $session
    ): void {
        $this->authSessionRepository
            ->expects($this->once())
            ->method('findById')
            ->willReturn($session);
    }

    protected function expectUserLookup(User $user): void
    {
        $this->userRepository
            ->expects($this->once())
            ->method('findById')
            ->willReturn($user);
    }

    protected function expectNeverSessionOrUserLookup(): void
    {
        $this->authSessionRepository
            ->expects($this->never())
            ->method('findById');
        $this->userRepository
            ->expects($this->never())
            ->method('findById');
    }

    protected function expectNeverUserLookup(): void
    {
        $this->userRepository
            ->expects($this->never())
            ->method('findById');
    }

    protected function expectInvalidTokenException(): void
    {
        $this->expectException(
            UnauthorizedHttpException::class
        );
        $this->expectExceptionMessage(
            'Invalid refresh token.'
        );
    }

    /**
     * @param array<string, string|int> $capturedPayload
     */
    protected function expectSuccessfulRotation(
        AuthSession $session,
        User $user,
        string $accessToken,
        array &$capturedPayload
    ): void {
        $this->expectSaveThenSupersede($session);
        $this->refreshTokenRepository->expects($this->once())
            ->method('markAsRotatedIfActive')->willReturn(true);
        $this->configureTokenRotationFactories();
        $this->accessTokenFactory
            ->expects($this->once())
            ->method('create')
            ->with($this->callback(
                static function (array $p) use (&$capturedPayload): bool {
                    $capturedPayload = $p;
                    return true;
                }
            ))
            ->willReturn($accessToken);
        $this->expectRotatedEventPublished($session, $user);
    }

    protected function expectGraceEligibilityCheck(bool $granted): void
    {
        $this->refreshTokenRepository
            ->expects($this->once())
            ->method('markGraceUsedIfEligible')
            ->with(
                $this->isType('string'),
                $this->callback(
                    static function (DateTimeImmutable $windowStart): bool {
                        return $windowStart->getTimestamp()
                            < (new DateTimeImmutable())->getTimestamp();
                    }
                ),
                $this->isInstanceOf(DateTimeImmutable::class)
            )
            ->willReturn($granted);
    }

    protected function expectSuccessfulGraceReuse(
        AuthSession $session,
        User $user,
        string $accessToken
    ): void {
        $this->expectSaveThenSupersede($session);
        $this->expectGraceEligibilityCheck(true);
        $this->configureTokenRotationFactories();
        $this->accessTokenFactory
            ->expects($this->once())
            ->method('create')
            ->willReturn($accessToken);
        $this->expectRotatedEventPublished($session, $user);
    }

    /**
     * Asserts the single-active-token invariant: the new token is saved first,
     * then every other active token of the session is superseded, excluding the
     * saved token's id, with the issue time of the new token.
     */
    protected function expectSaveThenSupersede(AuthSession $session): void
    {
        $calls = [];
        $savedToken = null;
        $this->refreshTokenRepository
            ->expects($this->once())
            ->method('save')
            ->willReturnCallback(
                function (AuthRefreshToken $token) use (&$calls, &$savedToken, $session): void {
                    $calls[] = 'save';
                    $savedToken = $token;
                    $this->assertSame($session->getId(), $token->getSessionId());
                }
            );
        $this->refreshTokenRepository
            ->expects($this->once())
            ->method('supersedeActiveBySessionId')
            ->willReturnCallback(
                function (
                    string $sessionId,
                    string $exceptTokenId,
                    DateTimeImmutable $supersededAt
                ) use (&$calls, &$savedToken, $session): void {
                    $this->assertSame(['save'], $calls);
                    $this->assertSame($session->getId(), $sessionId);
                    $this->assertSame($savedToken->getId(), $exceptTokenId);
                    $this->assertEquals(
                        $supersededAt->modify('+1 month'),
                        $savedToken->getExpiresAt()
                    );
                }
            );
    }

    protected function expectNeverSupersede(): void
    {
        $this->refreshTokenRepository
            ->expects($this->never())
            ->method('supersedeActiveBySessionId');
    }

    protected function expectFailedAtomicRotation(): void
    {
        $this->refreshTokenRepository
            ->expects($this->once())
            ->method('markAsRotatedIfActive')
            ->willReturn(false);
    }

    protected function configureTokenRotationFactories(): void
    {
        $this->authTokenFactory
            ->method('generateOpaqueToken')
            ->willReturn($this->generatedRefreshToken);
        $this->configureCreateRefreshTokenCallback();
        $this->configureJwtPayloadFactory();
    }

    protected function configureCreateRefreshTokenCallback(): void
    {
        $this->authTokenFactory
            ->method('createRefreshToken')
            ->willReturnCallback(
                static function (
                    string $sessionId,
                    string $plain,
                    DateTimeImmutable $issuedAt
                ): AuthRefreshToken {
                    return new AuthRefreshToken(
                        (string) new Ulid(),
                        $sessionId,
                        $plain,
                        $issuedAt->modify('+1 month')
                    );
                }
            );
    }

    protected function configureJwtPayloadFactory(): void
    {
        $this->authTokenFactory
            ->method('buildJwtPayload')
            ->willReturnCallback(
                static fn (
                    User $u,
                    string $sid,
                    DateTimeImmutable $iat
                ): array => [
                    'sub' => $u->getId(),
                    'iss' => 'vilnacrm-user-service',
                    'aud' => 'vilnacrm-api',
                    'exp' => $iat->getTimestamp() + 900,
                    'iat' => $iat->getTimestamp(),
                    'nbf' => $iat->getTimestamp(),
                    'jti' => 'test-jti',
                    'sid' => $sid,
                    'roles' => ['ROLE_USER'],
                ]
            );
    }

    protected function invokeHandler(
        string $plainToken
    ): RefreshTokenCommandResponse {
        $handler = $this->createHandler();
        $command = new RefreshTokenCommand($plainToken);

        return $handler->__invoke($command);
    }

    /**
     * @param array<string, string|int> $capturedPayload
     */
    protected function assertJwtPayloadContents(
        array $capturedPayload,
        string $userId,
        string $sessionId
    ): void {
        $this->assertSame(
            $userId,
            $capturedPayload['sub']
        );
        $this->assertSame(
            $sessionId,
            $capturedPayload['sid']
        );
        $this->assertIsInt($capturedPayload['iat']);
        $this->assertIsInt($capturedPayload['exp']);
        $this->assertSame(
            900,
            $capturedPayload['exp'] - $capturedPayload['iat']
        );
        $this->assertIsString($capturedPayload['jti']);
        $this->assertSame(
            ['ROLE_USER'],
            $capturedPayload['roles']
        );
    }

    protected function assertOpaqueTokenFormat(
        string $token
    ): void {
        $this->assertSame(43, strlen($token));
        $this->assertStringNotContainsString('=', $token);
        $this->assertMatchesRegularExpression(
            '/^[A-Za-z0-9\-_]+$/',
            $token
        );
    }

    protected function createHandler(
        int $refreshTokenGraceWindowSeconds = 60
    ): RefreshTokenCommandHandler {
        return new RefreshTokenCommandHandler(
            $this->refreshTokenRepository,
            new RefreshTokenContextResolver(
                $this->refreshTokenRepository,
                $this->authSessionRepository,
                $this->userRepository,
            ),
            $this->createTokenIssuer(),
            $this->createTheftDetector(),
            $refreshTokenGraceWindowSeconds,
        );
    }

    protected function expectRotatedEventPublished(AuthSession $session, User $user): void
    {
        $this->publisher
            ->expects($this->once())
            ->method('publishTokenRotated')
            ->with($session->getId(), $user->getId());
    }

    protected function createValidRefreshToken(
        string $plainToken
    ): AuthRefreshToken {
        return new AuthRefreshToken(
            (string) new Ulid(),
            (string) new Ulid(),
            $plainToken,
            new DateTimeImmutable('+1 month')
        );
    }

    protected function createValidSession(
        string $sessionId
    ): AuthSession {
        $createdAt = new DateTimeImmutable('-5 minutes');

        return new AuthSession(
            $sessionId,
            $this->faker->uuid(),
            '127.0.0.1',
            'Test Agent',
            $createdAt,
            $createdAt->modify('+15 minutes'),
            false
        );
    }

    protected function createExpiredSession(
        string $sessionId
    ): AuthSession {
        return new AuthSession(
            $sessionId,
            $this->faker->uuid(),
            '127.0.0.1',
            'Expired Agent',
            new DateTimeImmutable('-2 hours'),
            new DateTimeImmutable('-1 hour'),
            false
        );
    }

    protected function createUser(): User
    {
        return $this->userFactory->create(
            $this->faker->email(),
            $this->faker->firstName(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString(
                $this->faker->uuid()
            )
        );
    }

    private function createTokenIssuer(): RefreshTokenIssuer
    {
        return new RefreshTokenIssuer(
            $this->refreshTokenRepository,
            $this->accessTokenFactory,
            $this->authTokenFactory,
            $this->publisher,
        );
    }

    private function createTheftDetector(): RefreshTokenTheftDetector
    {
        return new RefreshTokenTheftDetector(
            $this->refreshTokenRepository,
            $this->authSessionRepository,
            $this->publisher,
        );
    }
}
