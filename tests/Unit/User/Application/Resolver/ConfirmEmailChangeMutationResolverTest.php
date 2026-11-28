<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\ConfirmEmailChangeCommand;
use App\User\Application\Factory\ConfirmEmailChangeCommandFactory;
use App\User\Application\MutationInput\ConfirmEmailChangeMutationInput;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Resolver\ConfirmEmailChangeMutationResolver;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Exception\EmailChangeTokenNotFoundException;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

final class ConfirmEmailChangeMutationResolverTest extends UnitTestCase
{
    private EmailChangeRequestRepositoryInterface&MockObject $requests;
    private CommandBusInterface&MockObject $commandBus;
    private GetUserQueryHandlerInterface&MockObject $users;
    private MutationInputValidator&MockObject $validator;
    private ConfirmEmailChangeMutationResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->requests = $this->createMock(EmailChangeRequestRepositoryInterface::class);
        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->users = $this->createMock(GetUserQueryHandlerInterface::class);
        $this->validator = $this->createMock(MutationInputValidator::class);
        $this->resolver = new ConfirmEmailChangeMutationResolver(
            $this->requests,
            $this->commandBus,
            $this->users,
            $this->validator,
            new ConfirmEmailChangeCommandFactory()
        );
    }

    public function testDispatchesTheCommandForTheTokenOwner(): void
    {
        $user = (new UserFactory())->create(
            $this->faker->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );
        $request = new EmailChangeRequest(
            'c',
            'x',
            $user->getId(),
            'o@example.com',
            'n@example.com',
            new DateTimeImmutable('+1 hour'),
            new DateTimeImmutable()
        );
        $this->validator->expects($this->once())
            ->method('validate')
            ->with($this->equalTo(new ConfirmEmailChangeMutationInput('plain-token')));
        $this->requests->expects($this->once())->method('findByConfirmationToken')->with('plain-token')->willReturn($request);
        $this->users->expects($this->once())->method('handle')->with($user->getId())->willReturn($user);
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static fn (ConfirmEmailChangeCommand $c): bool => $c->user === $user && $c->request === $request
            ));

        $this->assertSame($user, $this->resolver->__invoke(null, ['args' => ['input' => ['token' => 'plain-token']]]));
    }

    public function testUnknownTokenIsRejected(): void
    {
        $this->requests->method('findByConfirmationToken')->willReturn(null);
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(EmailChangeTokenNotFoundException::class);

        $this->resolver->__invoke(null, ['args' => ['input' => ['token' => 'nope']]]);
    }
}
