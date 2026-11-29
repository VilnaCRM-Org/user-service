<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Query\FindUserByEmailQueryHandlerInterface;
use App\User\Application\Resolver\PasskeyUserResolver;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\DuplicateEmailException;
use App\User\Domain\Repository\UserRepositoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\ConflictHttpException;

final class PasskeyUserResolverTest extends UnitTestCase
{
    private FindUserByEmailQueryHandlerInterface&MockObject $findUserByEmail;
    private UserRepositoryInterface&MockObject $userRepository;
    private PasskeyUserResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->findUserByEmail = $this->createMock(FindUserByEmailQueryHandlerInterface::class);
        $this->userRepository = $this->createMock(UserRepositoryInterface::class);
        $this->resolver = new PasskeyUserResolver($this->userRepository, $this->findUserByEmail);
    }

    public function testFindUserIdByEmailReturnsIdOfExactMatch(): void
    {
        $email = $this->faker->unique()->safeEmail();
        $user = $this->createMock(User::class);
        $user->method('getId')->willReturn('exact-user-id');
        $this->findUserByEmail->expects($this->once())
            ->method('find')
            ->with($email)
            ->willReturn($user);

        $this->assertSame('exact-user-id', $this->resolver->findUserIdByEmail($email));
    }

    public function testFindUserIdByEmailReturnsIdOfMixedCaseLegacyMatch(): void
    {
        $user = $this->createMock(User::class);
        $user->method('getId')->willReturn('legacy-user-id');
        $this->findUserByEmail->expects($this->once())
            ->method('find')
            ->with('  legacy.user@example.com ')
            ->willReturn($user);

        $this->assertSame(
            'legacy-user-id',
            $this->resolver->findUserIdByEmail('  legacy.user@example.com ')
        );
    }

    public function testFindUserIdByEmailReturnsNullWhenNotFound(): void
    {
        $this->findUserByEmail->expects($this->once())->method('find')->willReturn(null);

        $this->assertNull($this->resolver->findUserIdByEmail($this->faker->safeEmail()));
    }

    public function testFindUserIdByEmailTreatsAmbiguousEmailAsUnknownUser(): void
    {
        $email = $this->faker->safeEmail();
        $this->findUserByEmail->expects($this->once())
            ->method('find')
            ->with($email)
            ->willThrowException(new DuplicateEmailException($email));

        $this->assertNull($this->resolver->findUserIdByEmail($email));
    }

    public function testAssertEmailIsAvailablePassesWhenNobodyOwnsEmail(): void
    {
        $email = $this->faker->safeEmail();
        $this->findUserByEmail->expects($this->once())
            ->method('find')
            ->with($email)
            ->willReturn(null);

        $this->resolver->assertEmailIsAvailable($email);
    }

    public function testAssertEmailIsAvailableRejectsExactMatch(): void
    {
        $this->findUserByEmail->expects($this->once())
            ->method('find')
            ->willReturn($this->createMock(User::class));

        $this->assertEmailTaken();
    }

    public function testAssertEmailIsAvailableRejectsMixedCaseLegacyMatch(): void
    {
        $this->findUserByEmail->expects($this->once())
            ->method('find')
            ->with('Legacy.User@Example.com')
            ->willReturn($this->createMock(User::class));

        $this->assertEmailTaken('Legacy.User@Example.com');
    }

    public function testAssertEmailIsAvailableRejectsAmbiguousEmail(): void
    {
        $email = $this->faker->safeEmail();
        $this->findUserByEmail->expects($this->once())
            ->method('find')
            ->willThrowException(new DuplicateEmailException($email));

        $this->assertEmailTaken($email);
    }

    public function testSaveStoresUser(): void
    {
        $user = $this->createMock(User::class);
        $this->userRepository->expects($this->once())->method('save')->with($user);

        $this->resolver->save($user);
    }

    public function testSaveReportsConcurrentDuplicateEmailAsConflict(): void
    {
        $email = $this->faker->safeEmail();
        $duplicate = new DuplicateEmailException($email);
        $this->userRepository->expects($this->once())
            ->method('save')
            ->willThrowException($duplicate);

        try {
            $this->resolver->save($this->createMock(User::class));
            self::fail('Expected a conflict for a concurrently registered email.');
        } catch (ConflictHttpException $exception) {
            $this->assertSame('Email is already registered.', $exception->getMessage());
            $this->assertSame($duplicate, $exception->getPrevious());
        }
    }

    private function assertEmailTaken(?string $email = null): void
    {
        try {
            $this->resolver->assertEmailIsAvailable($email ?? $this->faker->safeEmail());
            self::fail('Expected a conflict for an already registered email.');
        } catch (ConflictHttpException $exception) {
            $this->assertSame('Email is already registered.', $exception->getMessage());
        }
    }
}
