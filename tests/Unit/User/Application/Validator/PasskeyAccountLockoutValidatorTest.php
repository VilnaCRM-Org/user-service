<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\Shared\Application\Normalizer\EmailNormalizer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Provider\AccountLockoutProviderInterface;
use App\User\Application\Validator\PasskeyAccountLockoutValidator;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\LockedHttpException;

final class PasskeyAccountLockoutValidatorTest extends UnitTestCase
{
    private AccountLockoutProviderInterface&MockObject $lockoutProvider;
    private SignInPublisherInterface&MockObject $signInPublisher;
    private PasskeyAccountLockoutValidator $validator;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->lockoutProvider = $this->createMock(AccountLockoutProviderInterface::class);
        $this->signInPublisher = $this->createMock(SignInPublisherInterface::class);
        $this->validator = new PasskeyAccountLockoutValidator(
            $this->lockoutProvider,
            $this->signInPublisher,
            new EmailNormalizer()
        );
    }

    public function testUnlockedAccountPasses(): void
    {
        $email = strtolower($this->faker->unique()->safeEmail());
        $this->lockoutProvider->expects($this->once())
            ->method('isLocked')
            ->with($email)
            ->willReturn(false);
        $this->lockoutProvider->expects($this->never())->method('lockoutSeconds');
        $this->signInPublisher->expects($this->never())->method('publishLockedOut');

        $this->validator->assertNotLocked($email);
    }

    public function testLockedAccountPublishesEventAndThrowsLockedResponse(): void
    {
        $email = strtolower($this->faker->unique()->safeEmail());
        $maxAttempts = $this->faker->numberBetween(3, 30);
        $lockoutSeconds = $this->faker->numberBetween(60, 3600);
        $this->lockoutProvider->method('isLocked')->with($email)->willReturn(true);
        $this->lockoutProvider->method('maxAttempts')->willReturn($maxAttempts);
        $this->lockoutProvider->method('lockoutSeconds')->willReturn($lockoutSeconds);
        $this->signInPublisher->expects($this->once())
            ->method('publishLockedOut')
            ->with($email, $maxAttempts, $lockoutSeconds);

        try {
            $this->validator->assertNotLocked(' ' . strtoupper($email) . ' ');
            self::fail('Expected the locked account to be rejected.');
        } catch (LockedHttpException $exception) {
            self::assertSame('Account temporarily locked', $exception->getMessage());
            self::assertSame(0, $exception->getCode());
            self::assertSame(
                ['Retry-After' => (string) $lockoutSeconds],
                $exception->getHeaders()
            );
        }
    }
}
