<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Resolver;

use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\UpdateUserCommandFactory;
use App\User\Application\Factory\UpdateUserCommandFactoryInterface;
use App\User\Application\Resolver\UserUpdateMutationResolver;
use App\User\Application\Transformer\UpdateUserMutationInputTransformer;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Factory\UserFactoryInterface;
use App\User\Domain\ValueObject\UserUpdate;
use Symfony\Bundle\SecurityBundle\Security;
use Symfony\Component\Security\Core\Authentication\Token\TokenInterface;

final class UserUpdateMutationResolverTest extends UnitTestCase
{
    private UserFactoryInterface $userFactory;
    private UuidTransformer $uuidTransformer;
    private UpdateUserCommandFactoryInterface $updateUserCommandFactory;
    private CommandBusInterface $commandBus;
    private MutationInputValidator $validator;
    private UpdateUserMutationInputTransformer $transformer;
    private UpdateUserCommandFactoryInterface $mockUpdateUserCommandFactory;
    private UserUpdateMutationResolver $resolver;
    private Security $security;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->userFactory = new UserFactory();
        $this->uuidTransformer = new UuidTransformer(new UuidFactory());
        $this->updateUserCommandFactory = new UpdateUserCommandFactory();
        $this->initializeMocks();
        $this->resolver = new UserUpdateMutationResolver(
            $this->commandBus,
            $this->validator,
            $this->transformer,
            $this->mockUpdateUserCommandFactory,
            $this->security
        );
    }

    public function testInvoke(): void
    {
        [$user, $email, $initials, $password] = $this->createTestUserData();
        $this->prepareExpectations($user, $email, $initials, $password);
        $input = $this->createFullInput($email, $initials, $password);

        $this->assertSame(
            $user,
            $this->resolver->__invoke($user, ['args' => ['input' => $input]]),
        );
    }

    public function testInvokeWithoutEmailUsesExistingEmail(): void
    {
        [$user, $email, $initials, $password] = $this->createTestUserData();
        $this->prepareExpectations($user, $email, $initials, $password);

        $input = [
            'initials' => $initials,
            'newPassword' => $password,
            'password' => $password,
        ];

        $this->assertSame(
            $user,
            $this->resolver->__invoke($user, ['args' => ['input' => $input]]),
        );
    }

    public function testInvokeWithoutInitialsUsesExistingInitials(): void
    {
        [$user, $email, $initials, $password] = $this->createTestUserData();
        $this->prepareExpectations($user, $email, $initials, $password);

        $input = [
            'email' => $email,
            'newPassword' => $password,
            'password' => $password,
        ];

        $this->assertSame(
            $user,
            $this->resolver->__invoke($user, ['args' => ['input' => $input]]),
        );
    }

    public function testInvokeWithoutNewPasswordLeavesThePasswordUntouched(): void
    {
        [$user, $email, $initials, $password] = $this->createTestUserData();
        $this->prepareExpectationsWithoutNewPassword($user, $email, $initials, $password);

        $input = [
            'email' => $email,
            'initials' => $initials,
            'password' => $password,
        ];

        $this->assertSame(
            $user,
            $this->resolver->__invoke($user, ['args' => ['input' => $input]]),
        );
    }

    public function testInvokeWithoutPasswordForwardsAnInitialsOnlyUpdate(): void
    {
        [$user, $email, $initials] = $this->createTestUserData();
        $this->prepareSecurityTokenExpectation('sid');
        $this->transformer->expects($this->once())->method('transform');
        $this->validator->expects($this->once())->method('validate');
        $updateData = new UserUpdate($email, 'NE', null, null, null);
        $this->prepareCommandExpectations($user, $updateData, 'sid');

        $this->assertSame(
            $user,
            $this->resolver->__invoke($user, ['args' => ['input' => ['initials' => 'NE']]])
        );
    }

    public function testInvokeForwardsTheTwoFactorCode(): void
    {
        [$user, $email, $initials, $password] = $this->createTestUserData();
        $this->prepareSecurityTokenExpectation('sid');
        $this->transformer->expects($this->once())->method('transform');
        $this->validator->expects($this->once())->method('validate');
        $updateData = new UserUpdate('new@example.com', $initials, null, null, '123456');
        $this->prepareCommandExpectations($user, $updateData, 'sid');

        $this->resolver->__invoke($user, ['args' => ['input' => [
            'email' => 'new@example.com',
            'twoFactorCode' => '123456',
        ]]]);
    }

    public function testInvokeWithNullSecurityToken(): void
    {
        [$user, $email, $initials, $password] = $this->createTestUserData();
        $this->security->expects($this->once())->method('getToken')->willReturn(null);
        $this->prepareEmptySessionExpectations($user, $email, $initials, $password);
        $input = $this->createFullInput($email, $initials, $password);

        $this->assertSame(
            $user,
            $this->resolver->__invoke($user, ['args' => ['input' => $input]]),
        );
    }

    public function testInvokeWithNonStringSessionId(): void
    {
        [$user, $email, $initials, $password] = $this->createTestUserData();
        $token = $this->createMock(TokenInterface::class);
        $token->method('getAttribute')->with('sid')->willReturn(null);
        $this->security->expects($this->once())->method('getToken')->willReturn($token);
        $this->prepareEmptySessionExpectations($user, $email, $initials, $password);
        $input = $this->createFullInput($email, $initials, $password);

        $this->assertSame(
            $user,
            $this->resolver->__invoke($user, ['args' => ['input' => $input]]),
        );
    }

    private function initializeMocks(): void
    {
        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->validator = $this->createMock(MutationInputValidator::class);
        $this->transformer = $this->createMock(UpdateUserMutationInputTransformer::class);
        $this->mockUpdateUserCommandFactory = $this->createMock(
            UpdateUserCommandFactoryInterface::class
        );
        $this->security = $this->createMock(Security::class);
    }

    /**
     * @return array{UserInterface, string, string, string}
     */
    private function createTestUserData(): array
    {
        $email = $this->faker->email();
        $initials = $this->faker->name();
        $password = $this->faker->password();
        $user = $this->userFactory->create(
            $email,
            $initials,
            $password,
            $this->uuidTransformer->transformFromString($this->faker->uuid())
        );

        return [$user, $email, $initials, $password];
    }

    /**
     * @return array<string, string>
     */
    private function createFullInput(
        string $email,
        string $initials,
        string $password
    ): array {
        return [
            'email' => $email,
            'initials' => $initials,
            'newPassword' => $password,
            'password' => $password,
        ];
    }

    private function prepareExpectations(
        UserInterface $user,
        string $email,
        string $initials,
        string $password
    ): void {
        $this->expectUpdate($user, new UserUpdate($email, $initials, $password, $password));
    }

    private function prepareExpectationsWithoutNewPassword(
        UserInterface $user,
        string $email,
        string $initials,
        string $password
    ): void {
        $this->expectUpdate($user, new UserUpdate($email, $initials, null, $password));
    }

    private function expectUpdate(UserInterface $user, UserUpdate $updateData): void
    {
        $currentSessionId = $this->faker->uuid();
        $this->prepareSecurityTokenExpectation($currentSessionId);
        $this->transformer->expects($this->once())
            ->method('transform')
            ->with($this->anything(), $user->getId());
        $this->validator->expects($this->once())->method('validate');
        $this->prepareCommandExpectations($user, $updateData, $currentSessionId);
    }

    private function prepareSecurityTokenExpectation(string $sessionId): void
    {
        $token = $this->createMock(TokenInterface::class);
        $token->expects($this->once())
            ->method('getAttribute')
            ->with('sid')
            ->willReturn($sessionId);
        $this->security->expects($this->once())
            ->method('getToken')
            ->willReturn($token);
    }

    private function prepareCommandExpectations(
        UserInterface $user,
        UserUpdate $updateData,
        string $sessionId
    ): void {
        $command = $this->updateUserCommandFactory->create($user, $updateData, $sessionId);
        $this->mockUpdateUserCommandFactory->expects($this->once())
            ->method('create')
            ->with($user, $updateData, $sessionId)
            ->willReturn($command);
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($command);
    }

    private function prepareEmptySessionExpectations(
        UserInterface $user,
        string $email,
        string $initials,
        string $password
    ): void {
        $updateData = new UserUpdate($email, $initials, $password, $password, null);
        $this->transformer->expects($this->once())
            ->method('transform')
            ->with($this->anything(), $user->getId());
        $this->validator->expects($this->once())->method('validate');
        $this->prepareCommandExpectations($user, $updateData, '');
    }
}
