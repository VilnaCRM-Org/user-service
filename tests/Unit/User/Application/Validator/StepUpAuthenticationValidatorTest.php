<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Application\Validator\TwoFactorCodeValidatorInterface;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

final class StepUpAuthenticationValidatorTest extends UnitTestCase
{
    private const NOW = 1_700_000_000;

    private AuthSessionRepositoryInterface&MockObject $sessions;
    private TwoFactorCodeValidatorInterface&MockObject $twoFactor;
    private StepUpAuthenticationValidator $validator;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $this->twoFactor = $this->createMock(TwoFactorCodeValidatorInterface::class);
        $clock = $this->createMock(CurrentTimestampProviderInterface::class);
        $clock->method('currentTimestamp')->willReturn(self::NOW);
        $this->validator = new StepUpAuthenticationValidator(
            $this->sessions,
            $clock,
            $this->twoFactor
        );
    }

    public function testRecentSignInIsAccepted(): void
    {
        $this->sessions->method('findById')->willReturn($this->session(self::NOW - 60));

        $this->validator->assertRecentSignIn('sid');

        $this->addToAssertionCount(1);
    }

    public function testSignInExactlyAtTheWindowEdgeIsAccepted(): void
    {
        $edge = self::NOW - StepUpAuthenticationValidator::SUDO_MODE_TTL_SECONDS;
        $this->sessions->method('findById')->willReturn($this->session($edge));

        $this->validator->assertRecentSignIn('sid');

        $this->addToAssertionCount(1);
    }

    public function testStaleSignInIsRejected(): void
    {
        $stale = self::NOW - StepUpAuthenticationValidator::SUDO_MODE_TTL_SECONDS - 1;
        $this->sessions->method('findById')->willReturn($this->session($stale));

        $this->expectException(AccessDeniedHttpException::class);
        $this->expectExceptionMessage('Re-authentication required.');

        $this->validator->assertRecentSignIn('sid');
    }

    public function testUnknownSessionIsRejected(): void
    {
        $this->sessions->method('findById')->willReturn(null);

        $this->expectException(AccessDeniedHttpException::class);
        $this->expectExceptionMessage('Re-authentication required.');

        $this->validator->assertRecentSignIn('');
    }

    public function testSecondFactorIsSkippedWhenNotEnabled(): void
    {
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');

        $this->validator->assertSecondFactor($this->user(false), null);
    }

    public function testSecondFactorCodeIsRequiredWhenEnabled(): void
    {
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');

        $this->expectException(AccessDeniedHttpException::class);
        $this->expectExceptionMessage('Two-factor code required.');

        $this->validator->assertSecondFactor($this->user(true), null);
    }

    public function testEmptySecondFactorCodeCountsAsMissing(): void
    {
        $this->expectException(AccessDeniedHttpException::class);

        $this->validator->assertSecondFactor($this->user(true), '');
    }

    public function testSecondFactorCodeIsVerifiedAndConsumed(): void
    {
        $user = $this->user(true);
        $this->twoFactor->expects($this->once())
            ->method('verifyAndConsumeOrFail')
            ->with($user, '123456');

        $this->validator->assertSecondFactor($user, '123456');
    }

    public function testAnAccountThatIsNotAUserEntityFailsClosed(): void
    {
        $account = $this->createMock(UserInterface::class);
        $account->method('isTwoFactorEnabled')->willReturn(true);
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');

        $this->expectException(AccessDeniedHttpException::class);
        $this->expectExceptionMessage('Two-factor code required.');

        $this->validator->assertSecondFactor($account, '123456');
    }

    public function testStepUpChecksBothFactors(): void
    {
        $user = $this->user(true);
        $this->sessions->expects($this->once())
            ->method('findById')
            ->willReturn($this->session(self::NOW));
        $this->twoFactor->expects($this->once())
            ->method('verifyAndConsumeOrFail')
            ->with($user, '654321');

        $this->validator->assertStepUp($user, 'sid', '654321');
    }

    public function testStepUpStopsBeforeTheSecondFactorWhenSignInIsStale(): void
    {
        $this->sessions->method('findById')->willReturn(null);
        $this->twoFactor->expects($this->never())->method('verifyAndConsumeOrFail');

        $this->expectException(AccessDeniedHttpException::class);

        $this->validator->assertStepUp($this->user(true), 'sid', '654321');
    }

    private function session(int $createdAt): AuthSession
    {
        $created = new DateTimeImmutable(sprintf('@%d', $createdAt));

        $expiresAt = $created->modify('+15 minutes');

        return new AuthSession('sid', 'uid', '127.0.0.1', 'UA', $created, $expiresAt, false);
    }

    private function user(bool $twoFactor): User
    {
        $user = (new UserFactory())->create(
            $this->faker->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );
        $user->setTwoFactorEnabled($twoFactor);

        return $user;
    }
}
