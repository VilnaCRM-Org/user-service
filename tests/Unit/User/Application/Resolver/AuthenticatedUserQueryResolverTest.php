<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Shared\Infrastructure\Factory\UuidFactory as SharedUuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\AuthorizationUserDto;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Resolver\AuthenticatedUserQueryResolver;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\UserNotFoundException;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Bundle\SecurityBundle\Security;
use Symfony\Component\Security\Core\User\UserInterface;

final class AuthenticatedUserQueryResolverTest extends UnitTestCase
{
    private Security&MockObject $security;
    private GetUserQueryHandlerInterface&MockObject $getUserQueryHandler;
    private AuthenticatedUserQueryResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->security = $this->createMock(Security::class);
        $this->getUserQueryHandler = $this->createMock(
            GetUserQueryHandlerInterface::class
        );
        $this->resolver = new AuthenticatedUserQueryResolver(
            $this->security,
            $this->getUserQueryHandler
        );
    }

    public function testInvokeReturnsTheAuthenticatedUser(): void
    {
        $userId = $this->faker->uuid();
        $ownRecord = $this->createMock(User::class);

        $this->security->expects($this->once())
            ->method('getUser')
            ->willReturn($this->createAuthorizationUserDto($userId));
        $this->getUserQueryHandler->expects($this->once())
            ->method('handle')
            ->with($userId)
            ->willReturn($ownRecord);

        $this->assertSame($ownRecord, ($this->resolver)(null, []));
    }

    public function testInvokeReturnsNullWhenTokenUserNoLongerExists(): void
    {
        $userId = $this->faker->uuid();

        $this->security->expects($this->once())
            ->method('getUser')
            ->willReturn($this->createAuthorizationUserDto($userId));
        $this->getUserQueryHandler->expects($this->once())
            ->method('handle')
            ->with($userId)
            ->willThrowException(new UserNotFoundException());

        $this->assertNull(($this->resolver)(null, []));
    }

    public function testInvokeReturnsNullWhenUserIsNotAuthorizationUser(): void
    {
        $this->security->expects($this->once())
            ->method('getUser')
            ->willReturn($this->createMock(UserInterface::class));
        $this->getUserQueryHandler->expects($this->never())
            ->method('handle');

        $this->assertNull(($this->resolver)(null, []));
    }

    public function testInvokeReturnsNullWhenNoUserIsAuthenticated(): void
    {
        $this->security->expects($this->once())
            ->method('getUser')
            ->willReturn(null);
        $this->getUserQueryHandler->expects($this->never())
            ->method('handle');

        $this->assertNull(($this->resolver)(null, []));
    }

    private function createAuthorizationUserDto(string $userId): AuthorizationUserDto
    {
        $uuidTransformer = new UuidTransformer(new SharedUuidFactory());

        return new AuthorizationUserDto(
            $this->faker->email(),
            $this->faker->name(),
            $this->faker->password(),
            $uuidTransformer->transformFromString($userId),
            true
        );
    }
}
