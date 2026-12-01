<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Resolver\AbstractEmailChangeTokenMutationResolver;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\EmailChangeTokenNotFoundException;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

abstract class EmailChangeTokenMutationResolverTestCase extends UnitTestCase
{
    protected EmailChangeRequestRepositoryInterface&MockObject $requests;
    protected CommandBusInterface&MockObject $commandBus;
    protected GetUserQueryHandlerInterface&MockObject $users;
    protected MutationInputValidator|MockObject $validator;
    private AbstractEmailChangeTokenMutationResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->requests = $this->createMock(EmailChangeRequestRepositoryInterface::class);
        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->users = $this->createMock(GetUserQueryHandlerInterface::class);
        $this->validator = $this->createMock(MutationInputValidator::class);
        $this->resolver = $this->createResolver();
    }

    public function testDispatchesTheCommandForTheTokenOwner(): void
    {
        $user = $this->createUser();
        $request = $this->createRequestFor($user->getId());
        $this->validator->expects($this->once())
            ->method('validate')
            ->with($this->equalTo($this->expectedInput('plain-token')));
        $this->requests->expects($this->once())
            ->method($this->consumeMethod())
            ->with('plain-token')
            ->willReturn($request);
        $this->users->expects($this->once())->method('handle')
            ->with($user->getId())->willReturn($user);
        $commandClass = $this->commandClass();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static fn (object $c): bool => $c instanceof $commandClass
                    && $c->user === $user
                    && $c->request === $request
            ));

        $this->assertSame($user, $this->invoke('plain-token'));
    }

    public function testUnknownTokenIsRejected(): void
    {
        $this->requests->method($this->consumeMethod())->willReturn(null);
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(EmailChangeTokenNotFoundException::class);

        $this->invoke('nope');
    }

    abstract protected function createResolver(): AbstractEmailChangeTokenMutationResolver;

    abstract protected function consumeMethod(): string;

    /** @return class-string */
    abstract protected function commandClass(): string;

    abstract protected function expectedInput(string $token): object;

    private function createUser(): User
    {
        return (new UserFactory())->create(
            $this->faker->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );
    }

    private function createRequestFor(string $userId): EmailChangeRequest
    {
        return new EmailChangeRequest(
            'c',
            'x',
            $userId,
            'o@example.com',
            'n@example.com',
            new DateTimeImmutable('+1 hour'),
            new DateTimeImmutable()
        );
    }

    private function invoke(string $token): ?object
    {
        return $this->resolver->__invoke(null, ['args' => ['input' => ['token' => $token]]]);
    }
}
