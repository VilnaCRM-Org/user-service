<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\CancelEmailChangeCommand;
use App\User\Application\Factory\CancelEmailChangeCommandFactory;
use App\User\Application\MutationInput\CancelEmailChangeMutationInput;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Resolver\CancelEmailChangeMutationResolver;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Exception\EmailChangeTokenNotFoundException;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;

final class CancelEmailChangeMutationResolverTest extends UnitTestCase
{
    private EmailChangeRequestRepositoryInterface&MockObject $requests;
    private CommandBusInterface&MockObject $commandBus;
    private GetUserQueryHandlerInterface&MockObject $users;
    private MutationInputValidator&MockObject $validator;
    private CancelEmailChangeMutationResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->requests = $this->createMock(EmailChangeRequestRepositoryInterface::class);
        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->users = $this->createMock(GetUserQueryHandlerInterface::class);
        $this->validator = $this->createMock(MutationInputValidator::class);
        $this->resolver = new CancelEmailChangeMutationResolver(
            $this->requests,
            $this->commandBus,
            $this->users,
            $this->validator,
            new CancelEmailChangeCommandFactory()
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
            ->with($this->equalTo(new CancelEmailChangeMutationInput('plain-token')));
        $this->requests->expects($this->once())->method('findByCancellationToken')->with('plain-token')->willReturn($request);
        $this->users->expects($this->once())->method('handle')->with($user->getId())->willReturn($user);
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static fn (CancelEmailChangeCommand $c): bool => $c->user === $user && $c->request === $request
            ));

        $this->assertSame($user, $this->resolver->__invoke(null, ['args' => ['input' => ['token' => 'plain-token']]]));
    }

    public function testUnknownTokenIsRejected(): void
    {
        $this->requests->method('findByCancellationToken')->willReturn(null);
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(EmailChangeTokenNotFoundException::class);

        $this->resolver->__invoke(null, ['args' => ['input' => ['token' => 'nope']]]);
    }
}
