<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use ApiPlatform\Validator\Exception\ValidationException;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Command\SetPasswordCommand;
use App\User\Application\Factory\SetPasswordCommandFactory;
use App\User\Application\MutationInput\SetPasswordMutationInput;
use App\User\Application\Resolver\SetPasswordMutationResolver;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Factory\UserFactory;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Bundle\SecurityBundle\Security;
use Symfony\Component\Security\Core\Authentication\Token\TokenInterface;
use Symfony\Component\Validator\ConstraintViolationList;

final class SetPasswordMutationResolverTest extends UnitTestCase
{
    private CommandBusInterface&MockObject $commandBus;
    private MutationInputValidator&MockObject $validator;
    private Security&MockObject $security;
    private SetPasswordMutationResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->validator = $this->createMock(MutationInputValidator::class);
        $this->security = $this->createMock(Security::class);
        $this->resolver = new SetPasswordMutationResolver(
            $this->commandBus,
            $this->validator,
            new SetPasswordCommandFactory(),
            $this->security
        );
    }

    public function testDispatchesTheCommandWithTheCurrentSession(): void
    {
        $user = $this->user();
        $token = $this->createMock(TokenInterface::class);
        $token->method('getAttribute')->with('sid')->willReturn('sid-1');
        $this->security->method('getToken')->willReturn($token);
        $this->validator->expects($this->once())
            ->method('validate')
            ->with($this->equalTo(new SetPasswordMutationInput('New1password', '123456')));
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static fn (SetPasswordCommand $c): bool => $c->user === $user
                    && $c->newPassword === 'New1password'
                    && $c->currentSessionId === 'sid-1'
                    && $c->twoFactorCode === '123456'
            ));

        $result = $this->resolver->__invoke($user, $this->args([
            'newPassword' => 'New1password',
            'twoFactorCode' => '123456',
        ]));

        $this->assertSame($user, $result);
    }

    public function testMissingTokenOrSessionYieldsAnEmptySessionId(): void
    {
        $this->security->method('getToken')->willReturn(null);
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static fn (SetPasswordCommand $c): bool => $c->currentSessionId === ''
                    && $c->twoFactorCode === null
            ));

        $this->resolver->__invoke($this->user(), $this->args(['newPassword' => 'New1password']));
    }

    public function testNonStringSessionIdYieldsAnEmptySessionId(): void
    {
        $token = $this->createMock(TokenInterface::class);
        $token->method('getAttribute')->willReturn(null);
        $this->security->method('getToken')->willReturn($token);
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static fn (SetPasswordCommand $c): bool => $c->currentSessionId === ''
            ));

        $this->resolver->__invoke($this->user(), $this->args(['newPassword' => 'New1password']));
    }

    public function testInvalidInputIsNotDispatched(): void
    {
        $this->validator->method('validate')
            ->willThrowException(new ValidationException(new ConstraintViolationList()));
        $this->commandBus->expects($this->never())->method('dispatch');

        $this->expectException(ValidationException::class);

        $this->resolver->__invoke($this->user(), $this->args(['newPassword' => 'weak']));
    }

    /**
     * @param array<string, string> $input
     *
     * @return array<string, array<string, array<string, string>>>
     */
    private function args(array $input): array
    {
        return ['args' => ['input' => $input]];
    }

    private function user(): \App\User\Domain\Entity\User
    {
        return (new UserFactory())->create(
            $this->faker->email(),
            'AB',
            $this->faker->password(),
            (new UuidTransformer(new UuidFactory()))->transformFromString($this->faker->uuid())
        );
    }
}
