<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\UpdateUserCommand;
use App\User\Application\Validator\StepUpAuthenticationValidator;
use App\User\Application\Validator\UpdateUserAuthorizationValidator;
use App\User\Domain\Contract\PasswordHasherInterface;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\InvalidPasswordException;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\ValueObject\UserUpdate;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

final class UpdateUserAuthorizationValidatorTest extends UnitTestCase
{
    private PasswordHasherInterface&MockObject $hasher;
    private StepUpAuthenticationValidator&MockObject $stepUp;
    private UpdateUserAuthorizationValidator $validator;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->hasher = $this->createMock(PasswordHasherInterface::class);
        $this->stepUp = $this->createMock(StepUpAuthenticationValidator::class);
        $this->validator = new UpdateUserAuthorizationValidator($this->hasher, $this->stepUp);
    }

    public function testInitialsOnlyNeedsNoProof(): void
    {
        $user = $this->user('owner@example.com');
        $this->hasher->expects($this->never())->method('verify');
        $this->stepUp->expects($this->never())->method('assertStepUp');

        $this->validator->validate(
            $this->command($user, new UserUpdate('owner@example.com', 'NE'))
        );

        $this->addToAssertionCount(1);
    }

    public function testCaseOnlyEmailResubmissionNeedsNoStepUp(): void
    {
        $user = $this->user('Owner@Example.com');
        $this->stepUp->expects($this->never())->method('assertStepUp');

        $this->validator->validate(
            $this->command($user, new UserUpdate('owner@example.com', 'NE'))
        );

        $this->addToAssertionCount(1);
    }

    public function testEmailChangeRequiresStepUpButNoPassword(): void
    {
        $user = $this->user('owner@example.com');
        $this->hasher->expects($this->never())->method('verify');
        $this->stepUp->expects($this->once())
            ->method('assertStepUp')
            ->with($user, 'sid', '123456');

        $this->validator->validate($this->command(
            $user,
            new UserUpdate('new@example.com', 'NE', null, null, '123456')
        ));
    }

    public function testEmailChangeIsRejectedWhenStepUpFails(): void
    {
        $user = $this->user('owner@example.com');
        $this->stepUp->method('assertStepUp')
            ->willThrowException(new AccessDeniedHttpException('Re-authentication required.'));

        $this->expectException(AccessDeniedHttpException::class);

        $this->validator->validate($this->command($user, new UserUpdate('new@example.com', 'NE')));
    }

    public function testPasswordChangeWithTheCorrectCurrentPasswordIsAccepted(): void
    {
        $user = $this->user('owner@example.com');
        $this->hasher->expects($this->once())
            ->method('verify')
            ->with($user->getPassword(), 'Old1password')
            ->willReturn(true);

        $this->validator->validate($this->command(
            $user,
            new UserUpdate('owner@example.com', 'NE', 'New1password', 'Old1password')
        ));

        $this->addToAssertionCount(1);
    }

    public function testPasswordChangeWithoutTheCurrentPasswordIsRejected(): void
    {
        $this->hasher->expects($this->never())->method('verify');

        $this->expectException(InvalidPasswordException::class);

        $this->validator->validate($this->command(
            $this->user('owner@example.com'),
            new UserUpdate('owner@example.com', 'NE', 'New1password')
        ));
    }

    public function testPasswordChangeWithAWrongCurrentPasswordIsRejected(): void
    {
        $this->hasher->method('verify')->willReturn(false);

        $this->expectException(InvalidPasswordException::class);

        $this->validator->validate($this->command(
            $this->user('owner@example.com'),
            new UserUpdate('owner@example.com', 'NE', 'New1password', 'Wrong1password')
        ));
    }

    public function testASuppliedCurrentPasswordIsVerifiedEvenWithoutAPasswordChange(): void
    {
        $this->hasher->method('verify')->willReturn(false);

        $this->expectException(InvalidPasswordException::class);

        $this->validator->validate($this->command(
            $this->user('owner@example.com'),
            new UserUpdate('owner@example.com', 'NE', null, 'Wrong1password')
        ));
    }

    public function testAnAccountWithoutAKnownPasswordCannotChangeItThroughUpdate(): void
    {
        $user = $this->user('owner@example.com');
        $user->markPasswordAsUnknown();
        $this->hasher->expects($this->never())->method('verify');

        $this->expectException(InvalidPasswordException::class);

        $this->validator->validate($this->command(
            $user,
            new UserUpdate('owner@example.com', 'NE', 'New1password', 'anything')
        ));
    }

    public function testAnAccountWithoutAKnownPasswordMayStillRename(): void
    {
        $user = $this->user('owner@example.com');
        $user->markPasswordAsUnknown();

        $this->validator->validate(
            $this->command($user, new UserUpdate('owner@example.com', 'NE'))
        );

        $this->addToAssertionCount(1);
    }

    private function command(User $user, UserUpdate $update): UpdateUserCommand
    {
        return new UpdateUserCommand($user, $update, 'sid');
    }

    private function user(string $email): User
    {
        return (new UserFactory())->create(
            $email,
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );
    }
}
